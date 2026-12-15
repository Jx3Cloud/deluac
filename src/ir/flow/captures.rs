//! Open upvalues on VM edges and the source bindings they came from.
use crate::bytecode::{Op, Operation, WordOrigin};
use crate::dialect::GotoMode;
use crate::ir::{JumpSite, Lift, ScopeExit};
use crate::registers::Registers;
use std::collections::BTreeMap;

// An upvalue can outlive its lexical binding when a goto skips a CLOSE.
// Retain the VM result. Only compute a second propagation when recovering
// the source actually requires a different set of open bindings.
pub(in crate::ir) struct CaptureFlow {
  vm_open: Vec<Registers>,
  lexical_open: Option<Vec<Registers>>,
  exits: BTreeMap<usize, ScopeExit>,
}

impl CaptureFlow {
  fn analyze(lift: &Lift<'_>) -> Self {
    let vm_open = lift.graph.open_captures();
    let mut exits = BTreeMap::new();
    if lift.f.language.goto_keyword {
      // Track creation sites in code order. A back edge can carry a
      // capture into an earlier arm, even before that arm creates it.
      let mut last_capture = [None; 256];
      for (pc, step) in lift.graph.iter() {
        match step.operation {
          Operation::Closure { .. } | Operation::ToClose(_) => {
            for slot in step.flow.reads.iter() {
              last_capture[slot] = Some(pc);
            }
          }
          Operation::Jump => {
            if let Some(scope) = lift.iteration_exit(pc, &vm_open, &last_capture) {
              exits.insert(pc, scope);
            }
          }
          _ => {}
        }
      }
    }
    let lexical_open = exits
      .values()
      .any(|s| s.escaped != Registers::EMPTY)
      .then(|| {
        lift
          .graph
          .open_captures_with_jump_closes(|pc| exits.get(&pc).map(|s| s.base))
      });
    Self {
      vm_open,
      lexical_open,
      exits,
    }
  }

  pub(in crate::ir) fn exposes_frame(&self) -> bool {
    self.lexical_open.is_some()
  }
}

impl Lift<'_> {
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
    self.capture_flow().exits.get(&pc).copied()
  }

  pub(in crate::ir) fn jump_site(&self, pc: usize) -> JumpSite {
    JumpSite {
      pc,
      scope: self.scope_exit(pc),
    }
  }

  // Both the transfer and the block it leaves can have a CLOSE. The
  // former runs on the jump path, the latter on the fallthrough path.
  fn iteration_exit(
    &self,
    pc: usize,
    open: &[Registers],
    last_capture: &[Option<usize>; 256],
  ) -> Option<ScopeExit> {
    let target = self.plain_jump_target(pc)?;
    if target <= pc + 1
      || self.f.code[pc.checked_sub(1)?].op.is_test()
      || self.f.code[pc].origin == WordOrigin::RepeatExit
    {
      return None;
    }
    let close_at = |at| match self.ins(at)? {
      (Op::Close, base, ..) => Some(base),
      _ => None,
    };
    // A jump over an else can separate the goto from the lexical CLOSE.
    let close = self.plain_jump_target(pc + 1).unwrap_or(pc + 1);
    if close <= pc || close >= target {
      return None;
    }
    let base = close_at(close)?;
    let (physical_pc, mut level, mut step) = match self.f.compiler.gotos {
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
    while let Some(next) = close_at(step) {
      level = level.min(next);
      step += 1;
    }
    let instruction = self.graph.at(step)?;
    let layout = self.f.compiler.loops;
    let (head, first) = match instruction.operation {
      Operation::IteratorStep { base, results } => (
        self.plain_jump_target(instruction.end)?,
        base + layout.generic_index + results,
      ),
      Operation::ForStep(base) => (self.target(step)?, base + layout.numeric_index + 1),
      _ => return None,
    };
    let at = physical_pc.min(pc);
    if head >= at {
      return None;
    }
    // The first body slot is a lower bound. Earlier declarations can
    // move a captured binding arbitrarily far above the loop controls.
    let captures = open[at] & !Registers::below(base);
    if captures == Registers::EMPTY
      || !self.options.lexical_goto_closes
        && (base < first
          || !captures
            .iter()
            .any(|r| last_capture[r].is_some_and(|site| site >= head)))
    {
      return None;
    }
    let escaped = captures & Registers::below(level);
    Some(ScopeExit {
      lexical_pc: close,
      physical_pc,
      base,
      closed: captures & !escaped,
      escaped,
    })
  }
}
