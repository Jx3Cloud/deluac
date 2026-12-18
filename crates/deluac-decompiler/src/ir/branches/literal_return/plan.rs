//! Identify the two returning arms and the value supplied by each
//! short-circuit edge. Lua 5.1 releases share a chunk format, so their
//! compiler versions alone cannot distinguish these paths.
use super::{ExitValue, LiteralReturn, LiteralTail, RegionBounds};
use crate::bytecode::{Op, Operation, Test};
use crate::ir::Lift;
use crate::structure::short_circuit::{GuardExpr, GuardReducer, MAX_GUARD_TERMS};

impl LiteralTail {
  // On a truthy jump to RETURN, the tested value itself can supply
  // the result. For exact output a negated test targeting the literal
  // can also be part of the disjunction before the final bare jump.
  pub(super) fn disjunction_edge(
    self,
    lift: &Lift<'_>,
    test: usize,
    jump: usize,
    literal: usize,
  ) -> bool {
    jump == self.return_pc && LiteralReturn::jump_on_truth(lift, test)
      || lift.retained_tests.is_none()
        && jump == literal
        && matches!(
          lift.graph.at(test).map(|step| &step.operation),
          Some(Operation::Test(Test::Truth {
            jump_on_truthy: false,
            ..
          }))
        )
  }
}

impl LiteralReturn {
  // A disjunction can jump past a later test straight to the then
  // arm. Follow that test's jump to find the other return.
  fn exit(lift: &Lift<'_>, mut pc: usize, end: usize) -> Option<usize> {
    for _ in 0..MAX_GUARD_TERMS {
      let mut jump = lift.plain_jump_target(pc + 1)?;
      if jump == pc + 2 && lift.ins(pc)?.0.is_test() {
        pc = *lift.next_control().get(jump)?;
        continue;
      }
      if jump == pc + 3 {
        jump = lift.plain_jump_target(pc + 2)?;
      }
      if jump <= pc + 3 || jump >= end {
        return None;
      }
      if lift.ins(jump - 3)?.0.is_test()
        && lift
          .plain_jump_target(jump - 2)
          .is_some_and(|to| to >= jump)
        && lift.plain_jump_target(jump - 1).is_some()
      {
        pc = jump - 3;
        continue;
      }
      // The final operand of (x or false) and (true or false)
      // can be a pair of bare jumps into the two arms.
      if lift.plain_jump_target(jump - 2) == Some(jump) {
        if let Some(dest) = lift
          .plain_jump_target(jump - 1)
          .filter(|to| *to > jump && *to < end)
        {
          jump = dest;
        }
      }
      match lift.ins(jump)? {
        _ if lift.ins(jump - 2)?.0.is_test() && lift.plain_jump_target(jump - 1).is_some() => {
          pc = jump - 2
        }
        (Op::Return, ..) => return Some(jump),
        (Op::LoadBool, _, b @ 0..=1, ..) => return Some(jump + 2 - b),
        _ => return None,
      }
    }
    None
  }

  pub(super) fn jump_on_truth(lift: &Lift<'_>, pc: usize) -> bool {
    match lift.graph.at(pc).map(|ins| &ins.operation) {
      Some(Operation::Test(Test::Truth { jump_on_truthy, .. })) => *jump_on_truthy,
      Some(Operation::TestSet(t)) => t.jump_on_truthy() == Some(true),
      _ => false,
    }
  }

  // Skip complete setup runs, including any payload words. Bound
  // the scan even when a distant exit is shared by many branches.
  pub(super) fn first_return(lift: &Lift<'_>, mut at: usize, end: usize) -> Option<usize> {
    for _ in 0..=2 * MAX_GUARD_TERMS {
      let pc = *lift.next_control().get(at)?;
      if pc >= end {
        return None;
      }
      if lift.ins(pc)?.0 == Op::Return {
        return Some(pc);
      }
      at = pc + 1;
    }
    None
  }

  pub(super) fn identify(lift: &Lift<'_>, pc: usize, bounds: &RegionBounds) -> Option<Self> {
    if !lift.f.compiler.may_jump_on_true_literal {
      return None;
    }
    let last_return = Self::exit(lift, pc, bounds.end)?;
    if last_return < pc + 9
      || last_return >= bounds.end
      || lift.ins(last_return - 2)?.0 != Op::LoadBool
    {
      return None;
    }
    let first_return = Self::first_return(lift, pc + 2, last_return - 6)?;
    let tail = LiteralTail::identify(lift, first_return + 2, last_return)?;
    if !matches!(lift.ins(first_return)?, (Op::Return, r, ..) if r <= tail.result)
      || bounds.arm_target(lift.plain_jump_target(first_return + 1)?) != last_return + 1
      || lift.captured_at(pc).contains(tail.result)
      || lift.has_external_entry(pc, last_return + 1)
      || lift.cuts_loop(pc, last_return + 1)
    {
      return None;
    }
    Self::guard(lift, pc, tail)
  }

  pub(super) fn guard(lift: &Lift<'_>, pc: usize, tail: LiteralTail) -> Option<Self> {
    let first_return = tail.jump - 2;
    let result = tail.result;
    let last_return = tail.return_pc;
    let literal = lift.plain_jump_target(tail.jump)?;
    let mut terms = GuardReducer::new();
    let mut exit_value = None;
    let mut jump_when_true = None;
    let mut start = pc;
    let mut accepted = None;
    for _ in 0..MAX_GUARD_TERMS {
      let test = *lift.next_control().get(start)?;
      let bare = test == start && lift.ins(test)?.0 == Op::Jmp;
      let fall = test + if bare { 1 } else { 2 };
      if fall > first_return || !bare && !lift.ins(test)?.0.is_test() {
        break;
      }
      let jump = lift.plain_jump_target(fall - 1)?;
      if jump == fall && bare && lift.retained_tests.is_some() {
        start = fall;
        continue;
      }
      if jump < fall
        || jump == fall
          && !bare
          && !matches!(
            lift.graph.at(test)?.operation,
            Operation::Test(Test::Compare { .. })
          )
      {
        break;
      }
      // In "(a or b) and false" a truthy value can jump directly
      // to RETURN. For exact output, group it with the other tests
      // before the bare jump. Readable code takes the actual exit.
      let positive = tail.disjunction_edge(lift, test, jump, literal);
      // Until the bare jump is consumed, a reduced prefix does
      // not yet include all the operands that can reach RETURN.
      if positive && jump_when_true.is_none() {
        jump_when_true = Some((fall..first_return).find(|&at| {
          lift.plain_jump_target(at) == Some(literal)
            && lift.ins(at - 1).is_some_and(|i| !i.0.is_test())
        })?);
      }
      let operand = match lift.graph.at(test)?.operation {
        Operation::TestSet(t)
          if t.jump_on_truthy().is_some()
            && t.copy.destination == result
            && t.copy.source <= result
            && jump == last_return =>
        {
          Some(t.copy.source)
        }
        Operation::Test(Test::Truth { register, .. })
          if register == result && jump == last_return =>
        {
          Some(register)
        }
        Operation::Test(_) if jump == literal || jump <= first_return => None,
        Operation::Jump
          if bare
            && (jump == literal || jump <= first_return)
            && (jump == literal
              || jump == fall
              || test > pc && lift.plain_jump_target(test - 1) == Some(fall)
              || lift.plain_jump_target(fall) == Some(literal)
              || jump == fall + 1 && lift.plain_jump_target(fall).is_some()
              || terms.reduced().is_some_and(|(target, _)| target == jump)) =>
        {
          None
        }
        _ => break,
      };
      // Only edges leaving the condition supply a return value.
      if let Some(src) = operand {
        exit_value = Some(match exit_value {
          Some(ExitValue::Literal | ExitValue::Mixed) => ExitValue::Mixed,
          _ => ExitValue::Operand(if test == pc { src } else { result }),
        });
      } else if jump == literal {
        exit_value = Some(match exit_value {
          Some(ExitValue::Operand(_) | ExitValue::Mixed) => ExitValue::Mixed,
          _ => ExitValue::Literal,
        });
      }
      let destination = if positive && lift.retained_tests.is_none() && jump_when_true != Some(fall)
      {
        jump_when_true?
      } else if jump == literal || jump == fall {
        last_return
      } else {
        jump
      };
      terms.push(
        fall,
        destination,
        GuardExpr::Test { start, test },
        GuardExpr::join,
      );
      if let Some((exit, guard)) = terms.reduced() {
        if exit == last_return && exit_value.is_some() && jump_when_true.is_none_or(|at| test >= at)
        {
          accepted = Some(Self {
            tail,
            then_start: fall,
            guard: guard.clone(),
            exit: exit_value?,
          });
        }
      }
      start = fall;
    }
    accepted
  }
}
