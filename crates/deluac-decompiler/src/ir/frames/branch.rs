//! Find operand frames that keep locals allocated across a branch.

use super::{AnalyzeOperandFramePaths, FramePathStep, Lift};
use crate::bytecode::{Arity, BlockInstruction, Exit, Op, Operation, RegisterValue};
use crate::ir::guards::MAX_GUARD_SETUP;
use crate::pass::Analyze;
use crate::registers::{slot, Registers};
use crate::source::OptimizationLevel;
use std::collections::BTreeSet;
use std::ops::Range;

const MAX_FRAME_WORDS: usize = 64;

pub(super) struct AnalyzeNilBranchFrame {
  pub end: usize,
}

impl Analyze<(&Lift<'_>, BlockInstruction<'_>, Range<usize>)> for AnalyzeNilBranchFrame {
  type Facts = Option<usize>;

  fn analyze(
    &self,
    (lift, first, slots): (&Lift<'_>, BlockInstruction<'_>, Range<usize>),
  ) -> Self::Facts {
    let base = slots.end;
    let end = self.end.min(first.pc + MAX_FRAME_WORDS);
    if matches!(first.operation, Operation::TestSet(_)) {
      let successors = guard_after_field_choices(lift, first.pc, end, slots.clone())?;
      return branch_assignment_end(lift, successors, slots, end);
    }
    if !matches!(first.operation, Operation::Load { destination, .. }
      | Operation::Method { destination, .. } if destination == base)
    {
      return None;
    }
    let successors = operand_frame_guard(lift, first.pc..end, slots.clone())?;
    branch_assignment_end(lift, successors, slots, end)
  }
}

fn guard_after_field_choices(
  lift: &Lift<'_>,
  mut at: usize,
  end: usize,
  slots: Range<usize>,
) -> Option<[usize; 2]> {
  let mut result = slots.end;
  // The first alternatives fill consecutive slots above the nil group.
  // They borrow an older receiver for both the test and the fallback.
  while let Some(test) = lift.test_set_for_lift(at) {
    if test.copy.destination != result
      || test.copy.source >= slots.start
      || test.jump_on_truthy() != Some(false)
      || lift.plain_jump_target(at + 1) != Some(at + 3)
      || !matches!(lift.ins(at + 2), Some((Op::GetTable, into, receiver, key, _))
        if into == result && receiver == test.copy.source && (key < slots.start || key >= 256))
      || at + 3 >= end
    {
      return None;
    }
    at += 3;
    result += 1;
  }
  let test = lift.graph.lift(at).ok()?;
  let (taken, skipped) = test.exit.branch()?;
  (matches!(test.operation, Operation::Test(_))
    && lift.graph.at(at)?.flow.reads & !Registers::below(slots.start) == Registers::EMPTY)
    .then_some([taken, skipped])
}

fn operand_frame_guard(
  lift: &Lift<'_>,
  window: Range<usize>,
  slots: Range<usize>,
) -> Option<[usize; 2]> {
  let base = slots.end;
  let above = !Registers::below(base);
  // A separate frame may read older locals and its own producers. A read
  // of the cleared slots during setup can instead be a staged nil operand.
  let mut available = Registers::below(slots.start);
  for step in lift.graph.lift_block(window) {
    let step = step.ok()?;
    let flow = lift.graph.at(step.pc)?.flow;
    if let (Operation::Test(_), Exit::Branch { taken, skipped }) = (step.operation, step.exit) {
      let jump = lift.graph.lift(taken).ok()?;
      return (matches!(jump.operation, Operation::Jump)
        && lift.live_at(step.pc) & available & above != Registers::EMPTY)
        .then_some([taken, skipped]);
    }
    let [Some((_, writes)), None] = flow.successors else {
      return None;
    };
    if step.exit != Exit::Next
      || flow.reads & !available != Registers::EMPTY
      || writes == Registers::EMPTY
      || writes & !above != Registers::EMPTY
    {
      return None;
    }
    match step.operation {
      Operation::Load { .. } | Operation::Method { .. } | Operation::Clear { .. } => {}
      Operation::Call {
        callee,
        arguments,
        results: Arity::Fixed(_),
      } if matches!(arguments.count, Arity::Fixed(_)) => {
        available &= Registers::below(callee);
      }
      _ => return None,
    }
    available |= writes;
  }
  None
}

fn branch_assignment_end(
  lift: &Lift<'_>,
  successors: [usize; 2],
  slots: Range<usize>,
  end: usize,
) -> Option<usize> {
  let mut pending = BTreeSet::from(successors);
  let above = !Registers::below(slots.end + 1);
  while let Some(pc) = pending.pop_first() {
    // A single remaining position is the continuation shared by the
    // forward paths. Look for assignments while those paths are distinct.
    if pending.is_empty() || pc >= end {
      break;
    }
    let step = lift.graph.lift(pc).ok()?;
    let flow = lift.graph.at(pc)?.flow;
    if matches!(step.operation, Operation::Load { destination, .. }
      if slots.contains(&destination))
      && flow.reads & above != Registers::EMPTY
    {
      return Some(step.end);
    }
    if !matches!(step.operation, Operation::Close(first) if first < slots.end) {
      pending.extend(
        flow
          .successors
          .into_iter()
          .flatten()
          .map(|(next, _)| next)
          .filter(|next| *next > pc),
      );
    }
  }
  None
}

/// Find an operand whose last read can precede the end of its local scope.
pub(in crate::ir) struct AnalyzeTestedLocalFrame {
  pub base: usize,
}

impl Analyze<(&Lift<'_>, usize)> for AnalyzeTestedLocalFrame {
  type Facts = Option<usize>;

  fn analyze(&self, (lift, test): (&Lift<'_>, usize)) -> Self::Facts {
    if lift.optimization != OptimizationLevel::Roundtrip
      || !matches!(lift.graph.lift(test).ok()?.operation, Operation::Test(_))
    {
      return None;
    }
    let jump = lift.plain_jump_target(test + 1)?;
    let fall = test + 2;
    if jump < fall {
      return None;
    }
    let minimum = self.base.max(usize::from(lift.f.signature.parameters));
    let tested = lift.graph.at(test)?.flow.reads & !Registers::below(minimum);
    tested.iter().find_map(|dst| {
      if !prepared_operand(lift, test, dst) {
        return None;
      }
      // A call or lookup initializes the result before both branches
      // overwrite it. Inlining it would require an extra nil declaration.
      let replaced = jump == fall + 2
        && lift.plain_jump_target(fall + 1) == Some(jump + 1)
        && lift.graph.value_destination(fall) == Some(dst)
        && lift.graph.value_destination(jump) == Some(dst)
        && lift.live_at(jump + 1).contains(dst);
      // A conditional update of a lower local can feed the next test.
      // Its body still allocates above the original operand, even when
      // the other edge leaves the scope and reuses the slot.
      let update = jump == fall + 1
        && lift.graph.value_destination(fall).is_some_and(|r| {
          r < dst
            && lift
              .graph
              .at(jump)
              .is_some_and(|t| t.flow.reads.contains(r))
        })
        && lift
          .graph
          .lift(jump)
          .is_ok_and(|t| matches!(t.operation, Operation::Test(_)))
        && lift.plain_jump_target(jump + 1).is_some()
        && lift.graph.value_destination(jump + 2) == Some(dst + 1);
      // Only one arm may use the binding. Stop that path at its
      // lexical end before the next statement reuses the slot.
      let arm_reserves = || {
        reserved_on_paths(lift, &[fall], dst, jump)
          || jump > fall
            && lift
              .plain_jump_target(jump - 1)
              .is_some_and(|join| join > jump && reserved_on_paths(lift, &[jump], dst, join))
      };
      (replaced
        || update
        || reserved_on_paths(lift, &[fall, jump], dst, lift.f.code.len())
        || arm_reserves())
      .then_some(dst + 1)
    })
  }
}

// Only retain an actual input of the test. A comparison can prepare
// another operand above it after the local's own initializer.
fn prepared_operand(lift: &Lift<'_>, test: usize, dst: usize) -> bool {
  for pc in (test.saturating_sub(MAX_GUARD_SETUP)..test).rev() {
    let Ok(step) = lift.graph.lift(pc) else {
      return false;
    };
    let (written, eligible) = match step.operation {
      Operation::Load { destination, value } if step.exit == Exit::Next => (
        destination,
        matches!(
          value,
          RegisterValue::Field { .. }
            | RegisterValue::Boolean(_)
            | RegisterValue::Global(_)
            | RegisterValue::Upvalue(_)
            | RegisterValue::UpvalueField { .. }
        ),
      ),
      Operation::Call {
        callee,
        results: Arity::Fixed(1),
        ..
      } => (callee, true),
      Operation::Method { destination, .. } => (destination, false),
      _ => return false,
    };
    if written <= dst {
      return written == dst && eligible;
    }
  }
  false
}

fn reserved_on_paths(lift: &Lift<'_>, entries: &[usize], dst: usize, boundary: usize) -> bool {
  let higher = !Registers::below(dst + 1);
  let bases = AnalyzeOperandFramePaths.analyze((lift, entries, |pc| {
    if pc >= boundary {
      return Some(FramePathStep::Exit);
    }
    let step = lift.graph.lift(pc).ok()?;
    if lift.graph.at(pc)?.flow.reads & higher != Registers::EMPTY {
      return None;
    }
    match (step.operation, step.exit) {
      (
        Operation::Return(_)
        | Operation::ForStep(_)
        | Operation::IteratorStep { .. }
        | Operation::Close(_),
        _,
      ) => Some(FramePathStep::Exit),
      // A break skips the loop's latch. Allocations after the loop
      // belong to a different scope.
      (Operation::Jump, Exit::Jump(target))
        if target <= pc
          || lift.graph.lift(target - 1).is_ok_and(|latch| {
            matches!(latch.operation, Operation::ForStep(_))
              && latch.exit.jump().is_some_and(|head| head <= pc)
          }) =>
      {
        Some(FramePathStep::Exit)
      }
      (Operation::Test(_), Exit::Branch { taken, skipped }) => Some(FramePathStep::Guard {
        jump: lift.plain_jump_target(taken)?,
        skipped,
      }),
      (Operation::Jump, Exit::Jump(_)) | (Operation::Store(_), Exit::Next) => {
        Some(FramePathStep::Follow)
      }
      (Operation::Load { destination, .. }, Exit::Next) if destination < dst => {
        Some(FramePathStep::Follow)
      }
      _ => {
        let base = match step.operation {
          Operation::Closure { target, .. } => target,
          _ => lift
            .indexed_store_base(pc, boundary)
            .or_else(|| step.value_destination())?,
        };
        (base == dst + 1).then_some(FramePathStep::Allocate(base))
      }
    }
  }));
  // Require positive evidence on at least one path. An exit alone
  // cannot distinguish a temporary from a local.
  bases == Some(slot(dst + 1)) && dst + 1 < usize::from(lift.f.signature.stack)
}
