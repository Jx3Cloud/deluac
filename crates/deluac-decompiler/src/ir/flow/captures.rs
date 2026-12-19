//! Open upvalues on VM edges and the source bindings they came from.
use crate::bytecode::{Op, Operation, WordOrigin};
use crate::dialect::GotoMode;
use crate::ir::{JumpSite, Lift, ScopeExit, Stmt};
use crate::registers::Registers;
use std::collections::BTreeMap;
use std::ops::Range;

// An upvalue can outlive its lexical binding when a goto skips a CLOSE.
// Retain the VM result. Only compute a second propagation when recovering
// the source actually requires a different set of open bindings.
pub(in crate::ir) struct CaptureFlow {
  vm_open: Vec<Registers>,
  lexical_open: Option<Vec<Registers>>,
  exits: BTreeMap<usize, LoopTransfer>,
}

struct LoopTransfer {
  latch: usize,
  scope: ScopeExit,
}

// During the forward scan, a failed test can identify the end of an
// arm, or simply skip the goto and enter the rest of a do block.
struct CaptureSites {
  last_capture: [Option<usize>; 256],
  arm_closes: BTreeMap<usize, usize>,
  skips: BTreeMap<usize, usize>,
  closes: Vec<usize>,
}

impl CaptureSites {
  fn new(lift: &Lift<'_>) -> Self {
    // A CLOSE synthesized from a closing jump belongs to that edge.
    // It cannot delimit the lexical scope of an unrelated transfer.
    let closes = lift
      .graph
      .iter()
      .filter_map(|(pc, step)| {
        let Operation::Close(base) = step.operation else {
          return None;
        };
        let transfer = matches!(
          lift.f.code.get(pc + 1).map(|w| w.origin),
          Some(WordOrigin::ClosingJump { shared: false })
        ) || lift.closes_at_terminal_label(pc + 1, base);
        (!transfer).then_some(pc)
      })
      .collect();
    Self {
      last_capture: [None; 256],
      arm_closes: BTreeMap::new(),
      skips: BTreeMap::new(),
      closes,
    }
  }

  fn record_test(&mut self, lift: &Lift<'_>, pc: usize) {
    let Some(target) = lift.plain_jump_target(pc) else {
      return;
    };
    if lift.test_threads_past_goto(pc + 1, target) {
      self.skips.insert(pc + 1, pc);
    }
    let Some(end) = lift.iteration_target(pc, target) else {
      return;
    };
    if end > pc + 1 {
      let last = end - 1;
      if self.closes.binary_search(&last).is_ok() {
        self.arm_closes.insert(last, pc);
      } else if matches!(lift.ins(last), Some((Op::Jmp, ..))) {
        self.skips.insert(last, pc);
        // A then arm also jumps over the following else or elseif.
        // Its lexical CLOSE precedes that jump, even if a goto to
        // the end of the loop makes both instructions unreachable.
        if last > pc + 1
          && self.closes.binary_search(&(last - 1)).is_ok()
          && lift.plain_jump_target(last).is_some_and(|join| join > end)
        {
          self.arm_closes.insert(last - 1, pc);
        }
      }
    }
  }

  // Return both the boundary and the range where the binding could
  // have been captured. This distinguishes a conditional goto from
  // an ordinary jump over an else arm with its own captured local.
  fn lexical_close(
    &self,
    lift: &Lift<'_>,
    pc: usize,
    limit: usize,
    head: usize,
    iterator: bool,
  ) -> Option<(usize, Range<usize>)> {
    // A test that skips an arm also skips its lexical CLOSE, even
    // when a break leaves the closing instruction unreachable.
    if let Some((&close, &test)) = self.arm_closes.range(pc + 1..limit).next() {
      return Some((close, head.max(test + 1)..pc));
    }
    // A break can have its own CLOSE anywhere after the goto. It
    // only runs on the path out of the loop, so keep looking for the
    // lexical boundary that the goto bypasses.
    let index = self.closes.partition_point(|&at| at <= pc);
    let close = self.closes[index..]
      .iter()
      .copied()
      .take_while(|&at| at < limit)
      .find(|&at| {
        lift.f.compiler.gotos != GotoMode::ReservedClose
          || lift.plain_jump_target(at + 1).is_none_or(|to| to <= limit)
      })?;
    // An unconditional transfer to the iterator can directly precede
    // the CLOSE, possibly separated by a jump over an else arm.
    if iterator && close == lift.plain_jump_target(pc + 1).unwrap_or(pc + 1) {
      return Some((close, head..pc));
    }
    // In a plain do block the capture must precede the test that
    // jumps over the goto and continues in the same binding's scope.
    Some((close, head..*self.skips.get(&pc)?))
  }
}

impl CaptureFlow {
  fn analyze(lift: &Lift<'_>) -> Self {
    let vm_open = lift.graph.open_captures();
    let mut exits = BTreeMap::new();
    if lift.f.language.goto_keyword {
      // Track creation sites in code order. A back edge can carry a
      // capture into an earlier arm, even before that arm creates it.
      let mut sites = CaptureSites::new(lift);
      for (pc, step) in lift.graph.iter() {
        match step.operation {
          Operation::Closure { .. } | Operation::ToClose(_) => {
            for slot in step.flow.reads.iter() {
              sites.last_capture[slot] = Some(pc);
            }
          }
          Operation::Jump => {
            if pc > 0 && lift.f.code[pc - 1].op.is_test() {
              sites.record_test(lift, pc);
            } else if let Some(scope) = lift.iteration_exit(pc, &vm_open, &sites) {
              exits.insert(pc, scope);
            }
          }
          _ => {}
        }
      }
    }
    let lexical_open = exits
      .values()
      .any(|s| s.scope.escaped != Registers::EMPTY)
      .then(|| {
        lift
          .graph
          .open_captures_with_jump_closes(|pc| exits.get(&pc).map(|s| s.scope.base))
      });
    Self {
      vm_open,
      lexical_open,
      exits,
    }
  }

  pub(in crate::ir) fn transfers_in(
    &self,
    body: Range<usize>,
    exit: usize,
  ) -> impl Iterator<Item = (usize, ScopeExit)> + '_ {
    self.exits.range(body).filter_map(move |(&pc, transfer)| {
      (transfer.latch + 1 == exit).then_some((pc, transfer.scope))
    })
  }

  pub(in crate::ir) fn exposes_frame(&self) -> bool {
    self.lexical_open.is_some()
  }
}

impl Lift<'_> {
  // In Lua 5.5 a goto closes registers at the destination label's
  // level. Its fallthrough counterpart at a terminal label uses
  // the same base. A higher CLOSE ends a captured then arm instead.
  pub(in crate::ir) fn closes_at_terminal_label(&self, jump: usize, base: usize) -> bool {
    self.f.compiler.gotos == GotoMode::ReservedClose
      && self.plain_jump_target(jump).is_some_and(|target| {
        target > jump
          && self.f.code[jump].origin != WordOrigin::ReservedClose
          && matches!(self.ins(target), Some((Op::Close, entry, ..)) if entry == base)
      })
  }

  // A final label lies outside every local in the function. Lua 5.5
  // closes from slot zero before jumping to its implicit return.
  pub(in crate::ir) fn terminal_goto(&self, pc: usize) -> Option<usize> {
    if self.f.compiler.gotos != GotoMode::ReservedClose || self.transfer_close(pc)? != 0 {
      return None;
    }
    let target = self.plain_jump_target(pc)?;
    // The jump over an ordinary else arm can follow CLOSE 0 and
    // reach the implicit return too. Require an intervening latch.
    (target + 1 == self.f.code.len()
      && matches!(self.ins(target), Some((Op::Return, _, 1, ..)))
      && self.exits_loop(pc, target))
    .then_some(target)
  }

  pub(in crate::ir) fn exits_loop(&self, pc: usize, target: usize) -> bool {
    self
      .loop_headers()
      .range(..=pc)
      .rev()
      .any(|(_, &latch)| pc < latch && latch < target)
  }

  pub(in crate::ir) fn capture_flow(&self) -> &CaptureFlow {
    self.captures.get_or_init(|| CaptureFlow::analyze(self))
  }

  // A capture created later can already be open on a loop back edge.
  // Slots reused after a *lexical* close can introduce fresh locals.
  pub(in crate::ir) fn captured_at(&self, pc: usize) -> Registers {
    if self.all_captures == Registers::EMPTY {
      return Registers::EMPTY;
    }
    let flow = self.capture_flow();
    flow.lexical_open.as_ref().unwrap_or(&flow.vm_open)[pc]
  }

  pub(in crate::ir) fn scope_exit(&self, pc: usize) -> Option<ScopeExit> {
    if self.all_captures == Registers::EMPTY || !self.f.language.goto_keyword {
      return None;
    }
    self.capture_flow().exits.get(&pc).map(|s| s.scope)
  }

  // A forward goto may close a wider range than the block's own
  // fallthrough CLOSE, for example at a terminal label after parameters.
  pub(in crate::ir) fn goto_lexical_close(&self, pc: usize) -> Option<usize> {
    if self.f.compiler.gotos != GotoMode::ReservedClose {
      return None;
    }
    let target = self.plain_jump_target(pc)?;
    let (Op::Close, base, ..) = self.ins(pc + 1)? else {
      return None;
    };
    (target > pc + 1 && self.has_label(target) && self.transfer_close(pc)? <= base).then_some(base)
  }

  pub(in crate::ir) fn goto_owns_close(&self, previous: &Stmt, jump: &Stmt) -> bool {
    let Stmt::Goto { site, label, live } = jump else {
      return false;
    };
    let Stmt::Close {
      pc, base, slots, ..
    } = previous
    else {
      return false;
    };
    // A heap cell has no lexical lifetime in the output. Its explicit
    // rebind must run on the jump path as well as on fallthrough.
    if *pc + 1 != site.pc || self.attempt.possible_cells & *slots != Registers::EMPTY {
      return false;
    }
    if let Some(scope) = site.scope {
      return scope.physical_pc == *pc;
    }

    if self.terminal_goto(site.pc).is_some()
      || self.goto_lexical_close(site.pc).is_some()
      || self.closes_at_terminal_label(site.pc, *base)
    {
      return true;
    }

    // A backward goto closes locals introduced after its label. Keeping
    // the CLOSE as a separate statement can put each closure in a new
    // wrapper and lose their shared upvalue identity. If another path
    // forces a retry with heap cells, retain the explicit cell updates.
    self.attempt.possible_cells == Registers::EMPTY
      && *slots != Registers::EMPTY
      && *label < site.pc
      && self.has_label(*label)
      && (*live | self.captured_at(*label)) & !Registers::below(*base) == Registers::EMPTY
  }

  pub(in crate::ir) fn jump_site(&self, pc: usize) -> JumpSite {
    JumpSite {
      pc,
      scope: self.scope_exit(pc).or_else(|| self.exit_to_close(pc)),
    }
  }

  // A goto can leave an arm through a wider close. Its lexical
  // boundary remains on the skipped path. Lua 5.4 closes on landing,
  // and 5.5 closes before the jump to a terminal function label.
  fn exit_to_close(&self, pc: usize) -> Option<ScopeExit> {
    let (Op::Close, base, ..) = self.ins(pc + 1)? else {
      return None;
    };
    let target = self.plain_jump_target(pc)?;
    // A jump over just the lexical CLOSE can belong to a skipped
    // block with its own label. Let that block own its bindings.
    if target <= pc + 2 {
      return None;
    }
    let physical_pc = match self.f.compiler.gotos {
      GotoMode::SeparateJump if matches!(self.ins(target), Some((Op::Close, outer, ..)) if outer <= base) => {
        target
      }
      GotoMode::ReservedClose if self.terminal_goto(pc).is_some() => pc - 1,
      _ => return None,
    };
    // A failed test can jump over the goto to the exit's own
    // destination. The exit jump itself is then unreachable.
    let start = self.threaded_exit_test(pc).unwrap_or(pc.min(physical_pc));
    let closed = self.captured_at(start) & !Registers::below(base);
    // Another arm can still reach the close at a loop latch with
    // these captures open. The loop owns that boundary in this case.
    if self.captured_at(pc + 1) & closed != Registers::EMPTY {
      return None;
    }
    (closed != Registers::EMPTY).then_some(ScopeExit {
      lexical_pc: pc + 1,
      physical_pc,
      base,
      closed,
      escaped: Registers::EMPTY,
    })
  }

  // A failed test may jump straight to the exit of the break that
  // follows the goto. Its fallthrough still consists of a single goto.
  pub(in crate::ir) fn test_threads_past_goto(&self, fall: usize, target: usize) -> bool {
    self.f.compiler.gotos == GotoMode::SeparateJump
      && target > fall + 1
      && self.plain_jump_target(fall + 1) == Some(target)
  }

  // In 'if test then goto step end goto exit' the test can
  // branch directly to exit. Both jumps remain in the bytecode.
  // Return the conditional jump that still sees the open locals.
  pub(in crate::ir) fn threaded_exit_test(&self, exit: usize) -> Option<usize> {
    if self.f.compiler.gotos != GotoMode::SeparateJump
      || exit < 3
      || !self.f.code[exit - 3].op.is_test()
    {
      return None;
    }
    let test = exit - 2;
    let skip = exit - 1;
    if !self.test_threads_past_goto(skip, self.plain_jump_target(test)?) {
      return None;
    }

    // The adjacent continuation and a jump through it both occur
    // in ordinary else arms. Also keep a skipped declaration when
    // its slot is still open at the continuation.
    let step = self.plain_jump_target(skip)?;
    if step == exit + 1
      || self.plain_jump_target(exit + 1) == Some(step)
      || self
        .scope_exit(skip)
        .is_some_and(|scope| scope.escaped != Registers::EMPTY)
    {
      return None;
    }
    Some(test)
  }

  // A goto at the end of a while body can thread through the latch
  // straight back to the loop header.
  fn iteration_target(&self, pc: usize, target: usize) -> Option<usize> {
    if target < pc {
      self.loop_headers().get(&target).copied()
    } else {
      Some(target)
    }
  }

  // Both the transfer and the block it leaves can have a CLOSE. The
  // former runs on the jump path, the latter on the fallthrough path.
  fn iteration_exit(
    &self,
    pc: usize,
    open: &[Registers],
    sites: &CaptureSites,
  ) -> Option<LoopTransfer> {
    let target = self.plain_jump_target(pc)?;
    if pc == 0 || self.f.code[pc].origin == WordOrigin::RepeatExit {
      return None;
    }
    let limit = self.iteration_target(pc, target)?;
    if limit <= pc + 1 {
      return None;
    }
    let close_at = |at| match self.ins(at)? {
      (Op::Close, base, ..) => Some(base),
      _ => None,
    };
    let (physical_pc, physical_base, mut step) = match self.f.compiler.gotos {
      GotoMode::SeparateJump => (target, close_at(target)?, target + 1),
      GotoMode::ReservedClose => (pc - 1, self.transfer_close(pc)?, target),
      GotoMode::DirectBranch => match self.f.code[pc].origin {
        WordOrigin::ClosingJump { shared: true } => (target, close_at(target)?, target + 1),
        WordOrigin::ClosingJump { shared: false } => (pc - 1, close_at(pc - 1)?, target),
        _ => return None,
      },
      _ => return None,
    };
    // A label may sit before several distinct closes for the arm,
    // loop body and iterator variables. A binding only escapes if it
    // survives the entire sequence on the way to the next iteration.
    let mut level = physical_base;
    while let Some(next) = close_at(step) {
      level = level.min(next);
      step += 1;
    }
    let at = physical_pc.min(pc);
    let mut enclosing = self
      .loop_headers()
      .range(..at)
      .rev()
      .filter(|&(_, &latch)| latch >= at);
    let (&inner, &last) = enclosing.next()?;
    // A break exits the innermost loop. Lua 5.5 can thread it
    // through an enclosing latch, but it still closes the same
    // registers as falling through the inner body.
    let threaded_break = self.f.compiler.gotos == GotoMode::ReservedClose
      && target < pc
      && self.plain_jump_target(last + 1) == Some(target)
      && close_at(last - 1) == Some(level);
    // An outer terminal label may itself be at the first word
    // after the inner latch. The goto can use its closing level.
    if target == last + 1 {
      let at_label = match self.f.compiler.gotos {
        GotoMode::SeparateJump => sites.skips.contains_key(&last),
        GotoMode::ReservedClose => {
          !matches!(self.ins(last - 1), Some((Op::TForLoop, ..)))
            && self.closes_at_terminal_label(pc, physical_base)
            || matches!(self.ins(last), Some((Op::Jmp, ..)))
              && close_at(last - 1).is_some_and(|base| physical_base < base)
        }
        _ => false,
      };
      if !at_label {
        return None;
      }
    } else if threaded_break {
      return None;
    }
    let (head, latch) = if last >= limit {
      (inner, last)
    } else {
      let (&head, &latch) = enclosing.find(|&(_, &latch)| latch >= limit)?;
      (head, latch)
    };
    if target < pc && head != target {
      return None;
    }
    let layout = self.f.compiler.loops;
    let first = match self.graph.at(latch)?.operation {
      Operation::ForStep(base) => base + layout.numeric_index + 1,
      _ => match self.graph.at(latch - 1).map(|ins| &ins.operation) {
        Some(Operation::IteratorStep { base, results }) => base + layout.generic_index + results,
        _ => self.f.incoming_registers(),
      },
    };
    let iterator = matches!(
      self.graph.at(step)?.operation,
      Operation::IteratorStep { .. } | Operation::ForStep(_)
    );
    let (lexical_pc, created) = sites
      .lexical_close(self, pc, limit, head, iterator)
      .or_else(|| {
        // A goto across an inner loop can bypass its body's lexical
        // close even when the enclosing label is just before until.
        if last >= limit {
          return None;
        }
        let generic = matches!(self.ins(last - 1), Some((Op::TForLoop, ..)));
        let close = last.checked_sub(1 + usize::from(generic))?;
        if pc < close
          && close_at(close)
            .is_some_and(|base| target > pc || last + 1 < limit || physical_base < base)
        {
          return Some((close, inner..pc));
        }
        (target == last + 1 && self.closes_at_terminal_label(pc, physical_base))
          .then_some((target, head..pc))
      })?;
    let base = close_at(lexical_pc)?;
    let captures = open[at] & !Registers::below(base);
    if captures == Registers::EMPTY {
      return None;
    }
    // The first body slot is a lower bound. An earlier iteration can
    // carry an open capture into an arm before that arm creates it.
    if !self.options.lexical_goto_closes
      && (base < first
        || !captures
          .iter()
          .any(|r| sites.last_capture[r].is_some_and(|site| created.contains(&site))))
    {
      return None;
    }
    let escaped = captures & Registers::below(level);
    Some(LoopTransfer {
      latch,
      scope: ScopeExit {
        lexical_pc,
        physical_pc,
        base,
        closed: captures & !escaped,
        escaped,
      },
    })
  }
}
