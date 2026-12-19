//! Recover locals whose implicit initialization preceded a Lua 5.1 guard.

use super::incoming_tests;
use crate::bytecode::{Arity, Exit, Operation};
use crate::ir::Lift;
use crate::registers::Registers;

// Tests of incoming arguments need no setup. The first temporary
// above them can reveal a gap, even after the legacy arg slot.
pub(super) fn entry_frame(lift: &Lift<'_>, incoming: usize) -> Option<usize> {
  let start = incoming_tests(lift, incoming)?;
  let first = lift.graph.at(start)?.possible_writes().iter().next()?;
  if first > incoming && tested_input(lift, start, first) {
    return Some(first);
  }
  // All tests lead to the same two arms, one ending in a single return.
  let other = lift.plain_jump_target(start.checked_sub(1)?)?;
  if other <= start
    || !(0..start).step_by(2).all(|pc| {
      lift
        .plain_jump_target(pc + 1)
        .is_some_and(|target| target == other || target <= start)
    })
  {
    return None;
  }
  let Operation::Return(result) = lift.graph.at(other - 1)?.operation else {
    return None;
  };
  if result.count != Arity::Fixed(1) {
    return None;
  }
  // A direct return of a parameter allocates nothing. If the first
  // path copies its result down, the register gap belongs to locals.
  if matches!(lift.graph.at(other)?.operation, Operation::Return(values)
    if values.first < incoming && values.count == Arity::Fixed(1))
  {
    if result.first == first
      && first >= incoming
      && other + 2 == lift.f.code.len()
      && unused_slots(lift, start, other, first)
    {
      return Some(usize::from(lift.f.signature.stack));
    }
    return (first > incoming && result.first <= first).then_some(first);
  }
  // Otherwise the first allocation on the alternative path identifies
  // the boundary. The first arm can update a local below it directly.
  let base = lift.graph.value_destination(other)?;
  (base > incoming && (first == base || first < base && result.first == first)).then_some(base)
}

// A call's arguments can include another call with an open result.
// No intermediate write may use a slot below the prospective test.
fn tested_input(lift: &Lift<'_>, mut pc: usize, first: usize) -> bool {
  while let Some(step) = lift.graph.at(pc) {
    match (step.operation, step.exit) {
      (Operation::Test(_), _) => return step.flow.reads.contains(first),
      (Operation::Load { destination, .. } | Operation::Method { destination, .. }, Exit::Next)
        if destination >= first => {}
      (
        Operation::Call {
          callee, results, ..
        },
        Exit::Next,
      ) if callee > first || callee == first && results == Arity::Fixed(1) => {}
      _ => return false,
    }
    pc = step.end;
  }
  false
}

// If neither return path could use the rest of the stack, only
// declarations account for the extra height above the minimum of two.
fn unused_slots(lift: &Lift<'_>, start: usize, end: usize, first: usize) -> bool {
  let stack = usize::from(lift.f.signature.stack);
  if stack <= 2 || stack <= first + 1 {
    return false;
  }
  let above = !Registers::below(first + 1);
  lift.graph.lift_block(start..end).all(|step| {
    let Ok(step) = step else { return false };
    matches!(
      step.operation,
      Operation::Load { .. }
        | Operation::Closure { .. }
        | Operation::Vararg(_)
        | Operation::TestSet(_)
        | Operation::Jump
        | Operation::Clear { .. }
        | Operation::Return(_)
    ) && lift
      .graph
      .at(step.pc)
      .is_some_and(|i| (i.possible_writes() | i.flow.reads) & above == Registers::EMPTY)
  })
}
