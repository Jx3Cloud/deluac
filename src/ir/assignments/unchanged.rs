//! Identify the last operand when assigning a local to itself emitted no copy.

use super::order::{ordered_store_source, target_precedes_operand};
use crate::ir::{Expr, Lift, Stmt};
use crate::pass::Analyze;
use crate::registers::Registers;

pub(in crate::ir) struct AnalyzeUnchangedTarget {
  pub prepared: Registers,
  pub at_entry: bool,
  pub store: usize,
  pub end: usize,
}

pub(in crate::ir) struct UnchangedTarget {
  pub register: usize,
  pub continuation: usize,
}

impl Analyze<(&Lift<'_>, &[Stmt])> for AnalyzeUnchangedTarget {
  type Facts = Option<UnchangedTarget>;

  fn analyze(&self, (lift, prefix): (&Lift<'_>, &[Stmt])) -> Self::Facts {
    let top = lift.staged_at(self.store)?.source;
    let incoming = lift.f.incoming_registers();
    let first = lift.graph.at(self.store)?;
    let implicit_nil = self.at_entry && top == incoming && !self.prepared.contains(top);
    if top < incoming
      || !(self.prepared.contains(top) || implicit_nil)
      || (lift.captured_at(self.store) | lift.live_at(first.end)).contains(top)
      || first.end < self.end
        && lift
          .staged_at(first.end)
          .is_some_and(|later| later.source > top)
    {
      return None;
    }

    // Follow the complete producer, including a method lookup or an
    // earlier choice. A name interned before the target identifies a
    // separate local and excludes the combined assignment.
    let mut producer = self.store..self.store;
    for stmt in prefix.iter().rev() {
      let Stmt::Set(targets, _) = stmt else { break };
      if !targets
        .iter()
        .all(|target| matches!(target, Expr::Reg(dst) if *dst >= top))
      {
        break;
      }
      let Some(span) = targets.range() else { break };
      if producer.end == self.store
        && targets
          .iter()
          .any(|target| matches!(target, Expr::Reg(dst) if *dst == top))
      {
        producer.end = span.end;
      }
      producer.start = span.start;
    }
    if ordered_store_source(lift, producer.start..self.store).is_some() {
      return None;
    }
    // One isolated store could just consume a local. Require separate
    // evidence that this value was staged before the discarded test.
    if !implicit_nil
      && !lift.continues_assignment(self.store, first.end, self.end)
      && !target_precedes_operand(lift, self.store, producer)
    {
      return None;
    }

    // The omitted target has no register number in the chunk. Use a
    // parameter whose identity assignment cannot conflict with a pending
    // store. Lua will emit the test and elide the copy again.
    let mut unavailable = Registers::EMPTY;
    let mut pc = self.store;
    loop {
      let step = lift.graph.at(pc)?;
      unavailable |= lift.staged_at(pc)?.target_reads | step.possible_writes();
      if !lift.continues_assignment(pc, step.end, self.end) {
        let register = (0..usize::from(lift.f.signature[1])).find(|r| !unavailable.contains(*r))?;
        return Some(UnchangedTarget {
          register,
          continuation: step.end,
        });
      }
      pc = step.end;
    }
  }
}
