//! A jump in place of a constant-true operand skips the rest of an
//! OR. The skipped terms can still reserve registers, and their edges
//! can target the return itself instead of the beginning of its arm.
use super::{ExitValue, LiteralReturn, LiteralTail, RegionBounds};
use crate::bytecode::{Op, Operation};
use crate::ir::guards::{join_predicates, reserve_condition_inputs};
use crate::ir::{binary, invert_guard, Condition, Expr, Lift, Stmt};
use crate::registers::Registers;
use crate::structure::short_circuit::{GuardExpr, GuardReducer, MAX_GUARD_TERMS};
use std::ops::Range;

impl Lift<'_> {
  // The right operand of "true or x" can be another constant. An
  // untested true emits nothing, while a false emits one jump.
  pub(super) fn skipped_disjunction(
    &mut self,
    pc: usize,
    start: usize,
    depth: usize,
    fallback: Option<Range<usize>>,
  ) -> Option<Expr> {
    let readable = self.retained_tests.is_some();
    if start <= pc + 2 {
      if readable {
        return Some(Expr::Bool(true));
      }
      return Some(binary("or", Expr::Bool(true), Expr::Bool(start == pc + 1)));
    }
    let mut terms = GuardReducer::new();
    let mut from = pc + 1;
    let mut jumps = 1;
    for _ in 0..MAX_GUARD_TERMS {
      if from == start {
        break;
      }
      if let Some(to) = self.plain_jump_target(from) {
        from += 1;
        if to == start {
          if !readable {
            jumps += 1;
          }
          continue;
        }
        let other = fallback.as_ref()?.start;
        if to != other && self.plain_jump_target(other) != Some(to) {
          return None;
        }
        terms.push(from, to, Expr::Bool(false), join_predicates);
        continue;
      }
      let test = if from + 2 == start && self.ins(from)?.0 == Op::TestSet {
        from
      } else {
        self.next_guard_test(from, start)?
      };
      let mut jump = self.plain_jump_target(test + 1)?;
      if let Some(arm) = &fallback {
        // A truthy test can jump past both boolean loads. In the
        // original expression its edge crossed the next false term.
        if jump + 1 == arm.end
          && test + 2 < start
          && LiteralReturn::jump_on_truth(self, test)
          && self.plain_jump_target(arm.start).is_some()
          && self.plain_jump_target(test + 2) == self.plain_jump_target(arm.start)
        {
          jump = test + 3;
        }
      }
      let predicate = self.branch_predicate(test)?;
      let (value, _) = self.inline_operand(from, test, predicate, depth)?;
      from = test + 2;
      terms.push(from, jump, value, join_predicates);
    }
    if from != start {
      return None;
    }
    let mut operand = terms.reduced()?.1.clone();
    reserve_condition_inputs(&mut operand, usize::from(self.f.signature.stack));
    for _ in 0..jumps {
      operand = binary("or", Expr::Bool(true), operand);
    }
    Some(operand)
  }

  pub(in crate::ir::branches) fn disjunction_returns(
    &mut self,
    pc: usize,
    start: usize,
    bounds: &RegionBounds,
  ) -> Option<(Stmt, usize)> {
    let plan = SkippedGuard::identify(self, pc, start, bounds)?;
    let stmt = self.try_lower(|lift| plan.lower(lift, bounds))?;
    Some((stmt, plan.other.end))
  }
}

struct SkippedGuard {
  pc: usize,
  start: usize,
  test: Option<usize>,
  join: usize,
  other: Range<usize>,
  holds_frame: bool,
  other_reserves: bool,
}

impl SkippedGuard {
  fn identify(lift: &Lift<'_>, pc: usize, start: usize, bounds: &RegionBounds) -> Option<Self> {
    if start <= pc || start >= bounds.end || lift.plain_jump_target(pc)? != start {
      return None;
    }
    let direct = start == pc + 1;
    let join = if direct {
      bounds.end
    } else {
      lift.plain_jump_target(start - 1)?
    };
    if join <= start || join > bounds.end {
      return None;
    }
    let first = LiteralReturn::first_return(lift, start, bounds.end)?;
    let end = bounds.arm_target(lift.plain_jump_target(first + 1)?);
    let other = first + 2..end;
    let next = *lift.next_control().get(start)?;
    if other.is_empty()
      || end > bounds.end
      || lift.ins(end - 1)?.0 != Op::Return
      || direct && next != first
      || lift.has_external_entry(pc, end)
      || lift.cuts_loop(pc, end)
    {
      return None;
    }
    // A test in the first return expression cannot branch into
    // the other arm. Such an edge belongs to a further guard.
    let test = (next < first
      && lift.ins(next)?.0.is_test()
      && lift
        .plain_jump_target(next + 1)
        .is_some_and(|at| other.contains(&at)))
    .then_some(next);
    if !direct && !other.contains(&join) && !(test.is_some() && join <= first) {
      return None;
    }
    let frame = lift.retained_tests.as_ref().and_then(|tests| tests.frame);
    let peak = frame.and_then(|frame| frame.skipped_reservation());
    let other_reserves = peak.is_some_and(|at| other.contains(&at));
    let holds_frame = other_reserves || peak.is_some_and(|at| (pc + 1..start).contains(&at));
    if lift.retained_tests.is_some() && !holds_frame && (test.is_none() || frame.is_none()) {
      return None;
    }
    Some(Self {
      pc,
      start,
      test,
      join,
      other,
      holds_frame,
      other_reserves,
    })
  }

  fn lower(&self, lift: &mut Lift<'_>, bounds: &RegionBounds) -> Option<Stmt> {
    let mut expr = lift.skipped_disjunction(self.pc, self.start, bounds.depth, None)?;
    let mut from = self.start;
    let other = self.other.start;
    let end = self.other.end;
    let tail = LiteralTail::identify(lift, other, end - 1);
    if let Some(test) = self.test {
      if let Some(tail) = tail {
        let plan = LiteralReturn::guard(lift, self.start, tail)?;
        if self.join < other && self.join != plan.then_start {
          return None;
        }
        if lift.retained_tests.is_some() && !matches!(plan.exit, ExitValue::Literal) {
          return self.return_operand(lift, bounds, plan, test);
        }
        let after = plan.predicate(lift, &plan.guard, bounds.depth)?;
        expr = if self.join == plan.then_start {
          binary("or", invert_guard(expr), after)
        } else {
          binary("and", expr, after)
        };
        from = plan.then_start;
      } else {
        if lift.plain_jump_target(test + 1)? != other
          || !matches!(lift.graph.at(test)?.operation, Operation::Test(_))
        {
          return None;
        }
        let (after, _) = lift.inline_guard_operand(self.start, test, bounds.depth)?;
        expr = binary("and", expr, after);
        from = test + 2;
      }
    }
    let mut guard = Condition::synthetic(expr);
    if lift.retained_tests.is_some() {
      guard.retain_frame();
    }
    let arm = lift.region(from, other - 1, bounds.depth + 1, bounds.loop_exit)?;
    if !matches!(arm.last(), Some(Stmt::Return { .. })) {
      return None;
    }
    let fallback = if let Some(tail) = tail {
      let value = tail.spelling(lift, bounds.depth)?;
      vec![tail.return_value(other, None, value)]
    } else {
      lift.region(other, end, bounds.depth + 1, bounds.loop_exit)?
    };
    Some(Stmt::If(guard, arm, fallback))
  }

  // A jump to RETURN can supply the tested value itself. Evaluate
  // that operand once and reuse the same slot on its returning edge.
  fn return_operand(
    &self,
    lift: &mut Lift<'_>,
    bounds: &RegionBounds,
    plan: LiteralReturn,
    test: usize,
  ) -> Option<Stmt> {
    let tail = plan.tail;
    match plan.exit {
      ExitValue::Mixed if self.other_reserves => {
        let top = usize::from(lift.f.signature.stack).checked_sub(1)?;
        plan.mixed_returns(
          lift,
          bounds,
          &mut Vec::new(),
          (top > tail.result).then_some(top),
        )
      }
      ExitValue::Operand(r)
        if r == tail.result
          && !self.holds_frame
          && matches!(plan.guard, GuardExpr::Test { .. })
          && !LiteralReturn::jump_on_truth(lift, test) =>
      {
        let value = plan.predicate(lift, &plan.guard, bounds.depth)?;
        let one = tail.test_once(lift, test, self.start..test + 1, value, false, None);
        let mut block = vec![one];
        block.extend(plan.then_arm(lift, bounds)?);
        Some(Stmt::locals(Registers::EMPTY, block))
      }
      _ => None,
    }
  }
}
