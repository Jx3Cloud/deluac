//! Find reuse of a completed operand window along its continuing paths.

use super::{
  AnalyzeDirectAssignmentFrame, AnalyzeNumericIteratorFrame, AnalyzeOperandFramePaths,
  FramePathStep,
};
use crate::bytecode::{Arity, Exit, Operation, Values};
use crate::ir::Lift;
use crate::pass::Analyze;
use crate::registers::{slot, Registers};
use crate::structure::AnalyzeValueRegion;

/// A conditional argument can hide the call that reuses an assignment's
/// operand frame. Every path must consume the same prepared callee, and
/// none can inspect it or change an enclosing binding along the way.
pub(in crate::ir) struct AnalyzeCallContinuation {
  pub start: usize,
  pub base: usize,
  pub end: usize,
}

impl Analyze<(&Lift<'_>, usize)> for AnalyzeCallContinuation {
  type Facts = Option<usize>;

  fn analyze(&self, (lift, branch): (&Lift<'_>, usize)) -> Self::Facts {
    let mut call = None;
    let entries = [branch];
    let below_arguments = Registers::below(self.base + 1);
    AnalyzeOperandFramePaths.analyze((lift, entries.as_slice(), |pc| {
      if pc >= self.end {
        return None;
      }
      let step = lift.graph.at(pc)?;
      match step.operation {
        Operation::Call { callee, .. } | Operation::TailCall { callee, .. }
          if callee == self.base =>
        {
          if *call.get_or_insert(pc) != pc {
            return None;
          }
          return Some(FramePathStep::Exit);
        }
        Operation::Load { .. }
        | Operation::Clear { .. }
        | Operation::Method { .. }
        | Operation::Test(_)
        | Operation::TestSet(_)
        | Operation::Jump
        | Operation::Call { .. }
        | Operation::Vararg(_)
        | Operation::NewTable { .. } => {}
        _ => return None,
      }
      (!step.flow.reads.contains(self.base)
        && step.possible_writes() & below_arguments == Registers::EMPTY)
        .then_some(FramePathStep::Follow)
    }))?;
    (!lift.has_external_entry(self.start, call? + 1)).then_some(self.base)
  }
}

pub(in crate::ir) struct AnalyzeReusedOperandFrame {
  pub base: usize,
  pub end: usize,
}

impl Analyze<(&Lift<'_>, usize)> for AnalyzeReusedOperandFrame {
  type Facts = bool;

  fn analyze(&self, (lift, start): (&Lift<'_>, usize)) -> bool {
    let window = !Registers::below(self.base);
    if start >= self.end
      || (lift.live_at(start) | lift.captured_at(start)) & window != Registers::EMPTY
    {
      return false;
    }

    let entries = [start];
    AnalyzeOperandFramePaths.analyze((lift, entries.as_slice(), |pc| {
      if pc >= self.end {
        return None;
      }
      let step = lift.graph.lift(pc).ok()?;
      let flow = lift.graph.at(pc)?.flow;
      if flow.reads & window != Registers::EMPTY {
        return None;
      }

      if flow
        .successors
        .into_iter()
        .flatten()
        .any(|(_, writes)| writes & window != Registers::EMPTY)
      {
        if step.exit != Exit::Next {
          let copy = lift.test_set_for_lift(pc)?.copy;
          if copy.destination != self.base || copy.source >= self.base {
            return None;
          }
          // The short-circuit value is the first operand of the new
          // frame when an independent operand opens directly above it.
          let choice =
            AnalyzeValueRegion::new(&lift.graph, lift.blocks.as_ref()).analyze(pc..self.end)?;
          let next = lift.graph.lift(choice.continuation).ok()?;
          return (choice.result == self.base
            && next.end <= self.end
            && lift.choice_starts_frame(next, self.base)
            && !lift.has_external_entry(pc, next.end))
          .then_some(FramePathStep::Allocate(self.base));
        }
        // A write to the window needs evidence of allocation. A dead
        // result may still belong to a local whose slot stays reserved.
        let base = lift
          .assignment_reuse_base(pc, self.end, false)
          .or_else(|| lift.prepared_assignment_base(pc, self.end))
          .or_else(|| lift.closure_frame_base(pc, self.end))
          .or_else(|| AnalyzeDirectAssignmentFrame { end: self.end }.analyze((lift, pc)))
          .or_else(|| AnalyzeNumericIteratorFrame { end: self.end }.analyze((lift, pc)));
        return base
          .filter(|&base| base == self.base)
          .map(FramePathStep::Allocate);
      }

      // These operations use the VM stack beyond their explicit writes.
      if matches!(
        step.operation,
        Operation::Call { .. }
          | Operation::IteratorStep { .. }
          | Operation::Vararg(Values {
            count: Arity::Open,
            ..
          })
      ) {
        return None;
      }
      // A path that terminates with no reads from the window supplies no
      // evidence, but it does not prevent another path from proving reuse.
      Some(FramePathStep::Follow)
    }))
      == Some(slot(self.base))
  }
}
