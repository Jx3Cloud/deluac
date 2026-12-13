//! Recover a tested operand whose two paths reach the same write.
//! An independent empty branch has the same edges, so the target must
//! have been prepared before the test.

use super::{BranchStep, LiftedTest, RegionBounds};
use crate::bytecode::{Arity, Exit, Operation, Store};
use crate::ir::{binary, frames::staged_store, Expr, Lift, Stmt};
use crate::pass::Plan;
use crate::registers::{slot, Registers};
use crate::source::OptimizationLevel;
use std::ops::Range;

enum Value {
  Direct(Store),
  Staged(usize),
}

struct RejoinedWrite {
  operand: Range<usize>,
  value: Value,
}

struct PlanRejoinedWrite<'a> {
  test: &'a LiftedTest,
  end: usize,
}

impl Plan<&Lift<'_>> for PlanRejoinedWrite<'_> {
  type Output = Option<RejoinedWrite>;

  fn plan(&self, lift: &Lift<'_>) -> Self::Output {
    let Self { test, end } = *self;
    let start = test.fallthrough();
    if lift.optimization != OptimizationLevel::Roundtrip
      || !test.is_single()
      || test.raw_jump != start
      || test.jump != start
      || start >= end
      || lift.plain_jump_target(test.last + 1)? != start
    {
      return None;
    }
    let mut steps = lift.graph.lift_block(start..end);
    let first = steps.next()?.ok()?;
    if first.exit != Exit::Next {
      return None;
    }
    let setup = test.predicate.setup()?;
    if let Operation::Store(store) = first.operation {
      lift.target_precedes_test(setup, store, first.pc, Registers::EMPTY)?;
      return (!lift.has_external_entry(test.first, first.end)).then_some(RejoinedWrite {
        operand: start..first.end,
        value: Value::Direct(store),
      });
    }

    // Follow the value until its store. It can occupy the same slot
    // through several computations, including both outputs of SELF
    // consumed by a fixed-result method call.
    let result = first.value_destination()?;
    let mut operand_end = first.end;
    let mut changed = Registers::EMPTY;
    for step in steps {
      let step = step.ok()?;
      if step.exit != Exit::Next {
        return None;
      }
      let flow = lift.graph.at(step.pc)?.flow;
      let [Some((_, writes)), None] = flow.successors else {
        return None;
      };
      if !flow.reads.contains(result) {
        if writes.contains(result) {
          return None;
        }
        changed |= writes;
        continue;
      }
      if step.value_destination() == Some(result) {
        if matches!(
          step.operation,
          Operation::Call {
            results: Arity::Open,
            ..
          }
        ) {
          return None;
        }
        operand_end = step.end;
        continue;
      }
      let Operation::Store(store) = step.operation else {
        return None;
      };
      if staged_store(step.operation)?.source != result
        || (lift.live_at(step.end) | lift.captured_at(step.pc)).contains(result)
        || lift.has_external_entry(test.first, step.end)
      {
        return None;
      }
      lift.target_precedes_test(setup, store, step.pc, changed | slot(result))?;
      return Some(RejoinedWrite {
        operand: start..operand_end,
        value: Value::Staged(result),
      });
    }
    None
  }
}

impl Lift<'_> {
  pub(super) fn rejoined_value(
    &mut self,
    test: &LiftedTest,
    bounds: &RegionBounds,
    prefix: &[Stmt],
  ) -> Option<BranchStep> {
    let plan = PlanRejoinedWrite {
      test,
      end: bounds.end,
    }
    .plan(self)?;
    let Range { start, end } = plan.operand;
    let mut write = match plan.value {
      Value::Direct(store) => self.lift_store(store, start, bounds, prefix, None),
      Value::Staged(result) => {
        let (value, written) = self.inline_operand(start, end, Expr::Reg(result), bounds.depth)?;
        let exposed =
          Registers::below(result) | self.captured_at(start) | (self.live_at(end) & !slot(result));
        if !written.contains(result) || written & exposed != Registers::EMPTY {
          return None;
        }
        Stmt::assign(vec![Expr::Reg(result)], vec![value])
      }
    };
    let Stmt::Set(_, values) = &mut write else {
      return None;
    };
    let [value] = values.as_mut_slice() else {
      return None;
    };
    // The test must run once. Both outcomes are falsy so the right
    // operand runs once too and delivers its original value, even nil.
    let left = binary("and", test.predicate.expr.clone(), Expr::Bool(false));
    *value = binary("or", left, std::mem::replace(value, Expr::Nil));
    Some(BranchStep::value(end, write))
  }
}
