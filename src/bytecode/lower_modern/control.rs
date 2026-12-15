//! Recover the original loop exits before the instruction stream changes
//! length. All targets here are offsets in the original prototype.
use crate::bytecode::modern::{Instruction, Opcode::*};
use crate::bytecode::{Op, Word, WordOrigin};
use anyhow::{ensure, Context, Result};
use std::collections::HashMap;
use std::ops::Range;

pub(super) struct ControlFlow<'a> {
  words: &'a [Instruction],
  lua55: bool,
  targets: Vec<bool>,
  local_joins: HashMap<usize, usize>,
  forwarded_exits: HashMap<(usize, usize), Vec<Range<usize>>>,
}

impl<'a> ControlFlow<'a> {
  pub(super) fn analyze(words: &'a [Instruction], lua55: bool) -> Self {
    // A dynamic lookup may be entered by a short-circuit branch after
    // the table operand has been computed on either path.
    let mut targets = vec![false; words.len()];
    for (pc, word) in words.iter().enumerate() {
      let delta = match word.op {
        Jmp => word.jump(),
        ForPrep | TForPrep => word.bx() as isize,
        TForLoop | ForLoop => -(word.bx() as isize),
        FalseSkip => 1,
        _ => continue,
      };
      if let Some(target) = (pc + 1)
        .checked_add_signed(delta)
        .and_then(|i| targets.get_mut(i))
      {
        *target = true;
      }
    }
    // The last compiler pass threads jumps through other jumps. A
    // TESTSET can therefore appear to break or restart a loop when its
    // value actually meets the fallback just before that transfer.
    // Restore the nearest unconditional jump only if both paths lead
    // to precisely the same target. Paired test jumps are not joins.
    let mut local_joins = HashMap::new();
    let mut transfer = None;
    for pc in (1..words.len()).rev() {
      if words[pc].op != Jmp {
        continue;
      }
      let Some(target) = (pc + 1).checked_add_signed(words[pc].jump()) else {
        continue;
      };
      match words[pc - 1].op {
        TestSet => {
          if let Some((join, exit)) = transfer {
            // The fallback may already be in the destination. In that
            // case the unconditional jump immediately follows TESTSET's.
            if exit == target && !(pc + 1..=join).contains(&target) {
              local_joins.insert(pc, join);
            }
          }
        }
        Eq | Lt | Le | EqK | EqI | LtI | LeI | GtI | GeI | Test => {}
        // A jump over LFALSESKIP / LOADTRUE is part of the
        // expression itself. The selected value bypasses both loads.
        _ if words.get(pc + 1).is_some_and(|next| next.op == FalseSkip) => transfer = None,
        _ => transfer = Some((pc, target)),
      }
    }
    // The instruction after a generic for's CLOSE may itself jump over
    // an else arm. Lua threads breaks straight to that final destination.
    // Reunite the equivalent exits before forming conditional regions.
    let mut forwarded_exits = HashMap::new();
    if lua55 {
      for (pc, loop_end) in words.iter().enumerate() {
        if loop_end.op == TForLoop
          && pc + 2 < words.len()
          && words[pc + 1].op == Close
          && words[pc + 2].op == Jmp
        {
          if let (Some(body), Some(exit)) = (
            (pc + 1).checked_sub(loop_end.bx()),
            (pc + 3).checked_add_signed(words[pc + 2].jump()),
          ) {
            forwarded_exits
              .entry((words[pc + 1].a, exit))
              .or_insert_with(Vec::new)
              .push(body..pc + 1);
          }
        }
      }
    }

    Self {
      words,
      lua55,
      targets,
      local_joins,
      forwarded_exits,
    }
  }

  pub(super) fn is_target(&self, pc: usize) -> bool {
    self.targets[pc]
  }

  // Lua 5.5 places the successful repeat close after the back edge,
  // while 5.4 places it before the restart close. Both tests end on
  // the same two scopes. Normalize their order for the loop graph.
  // Only an unconditional exit can be moved. The JMP paired with a
  // conditional goto must remain in the test's skipped slot.
  pub(super) fn repeat_close(&self, pc: usize) -> bool {
    let words = self.words;
    let ins = words[pc];
    self.lua55
      && ins.op == Jmp
      && ins.jump() == 2
      && pc + 3 < words.len()
      && pc > 0
      && !matches!(
        words[pc - 1].op,
        Eq | Lt | Le | EqK | EqI | LtI | LeI | GtI | GeI | Test | TestSet
      )
      && words[pc + 1].op == Close
      && words[pc + 2].op == Jmp
      && words[pc + 3].op == Close
      && words[pc + 1].a == words[pc + 3].a
      && words[pc + 2].jump() < -3
  }

  pub(super) fn jump(&self, pc: usize) -> Result<(Word, usize)> {
    let words = self.words;
    let ins = words[pc];
    let Instruction { op, a, .. } = ins;
    let bx = ins.bx();
    let (jump, base, delta) = match op {
      ForPrep => (Op::ForPrep, a, bx as isize),
      ForLoop => (Op::ForLoop, a, -(bx as isize)),
      TForPrep => (Op::Jmp, 0, bx as isize),
      TForLoop => {
        ensure!(
          pc > 0 && words[pc - 1].op == TForCall && words[pc - 1].a == a,
          "unpaired TFORLOOP"
        );
        (Op::Jmp, 0, -(bx as isize))
      }
      Jmp => (Op::Jmp, 0, ins.jump()),
      _ => unreachable!("expected a branch or loop instruction"),
    };
    let mut target = (pc + 1).checked_add_signed(delta).context("invalid jump")?;
    if let Some(&join) = self.local_joins.get(&pc) {
      return Ok((Word::abc(Op::Jmp, 0, 0, 0), join));
    }
    // Lua 5.4 emits a shared close immediately after the latch for
    // breaks out of a while body. The failed entry test bypasses
    // the close because none of those locals have been created yet.
    if !self.lua55
      && op == Jmp
      && target >= pc + 4
      && target <= words.len()
      && words[target - 1].op == Close
      && self.targets[target - 1]
      && words[target - 2].op == Jmp
      && words[target - 3].op == Close
      && words[target - 3].a == words[target - 1].a
      && (target - 1)
        .checked_add_signed(words[target - 2].jump())
        .is_some_and(|head| head <= pc)
    {
      target -= 1;
    }
    // A 5.5 break out of a generic for closes the same registers
    // as the exit after TFORLOOP. Share that exit for loop analysis.
    if op == Jmp
      && pc > 0
      && target > pc + 2
      && target <= words.len()
      && words[pc - 1].op == Close
      && words[target - 1].op == Close
      && words[target - 1].a == words[pc - 1].a
      && words[target - 2].op == TForLoop
      // A sibling arm can close the same register before skipping
      // this loop entirely. Only an edge inside its body can break it.
      && (target - 1).checked_sub(words[target - 2].bx()).is_some_and(|start| start <= pc)
    {
      target -= 1;
    }
    if op == Jmp && pc > 0 && words[pc - 1].op == Close {
      if let Some(region) = self
        .forwarded_exits
        .get(&(words[pc - 1].a, target))
        .and_then(|ranges| ranges.iter().find(|s| s.contains(&pc)))
      {
        target = region.end;
      }
    }
    let mut word = Word::abc(jump, base, 0, 0);
    if op == TForPrep {
      ensure!(
        words
          .get(target)
          .is_some_and(|w| w.op == TForCall && w.a == a),
        "TFORPREP has no matching TFORCALL"
      );
      word.origin = WordOrigin::PrepareIterator(a as u8);
    } else if self.lua55
      && op == Jmp
      && words.get(pc + 1).is_some_and(|w| w.op == Close && w.b == 1)
    {
      word.origin = WordOrigin::ReservedClose;
    }
    Ok((word, target))
  }
}
