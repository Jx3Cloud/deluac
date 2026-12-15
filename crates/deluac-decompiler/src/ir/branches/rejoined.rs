//! A test can short-circuit to the same instruction on both paths.
//! Preserve it as part of an expression only if a target or another
//! operand of the same consumer was already prepared before the test.

use super::{BranchStep, LiftedTest, RegionBounds};
use crate::bytecode::{BlockInstruction, Exit, Operation, Store};
use crate::ir::{
  assignments::AnalyzeUnchangedTarget,
  binary,
  frames::{staged_store, AnalyzeStagedResult},
  Expr, Lift, Stmt,
};
use crate::pass::{Analyze, Plan};
use crate::registers::{range, slot, Registers};
use crate::source::OptimizationLevel;
use crate::structure::AnalyzeValueRegion;
use std::ops::Range;

enum Value {
  Direct(Store),
  Unchanged(usize),
  Staged(usize),
}

struct RejoinedWrite {
  operand: Range<usize>,
  value: Value,
}

struct PlanRejoinedWrite<'a> {
  test: &'a LiftedTest,
  prefix: &'a [Stmt],
  end: usize,
}

impl Plan<&Lift<'_>> for PlanRejoinedWrite<'_> {
  type Output = Option<RejoinedWrite>;

  fn plan(&self, lift: &Lift<'_>) -> Self::Output {
    let Self { test, prefix, end } = *self;
    let start = test.raw_jump;
    if lift.optimization != OptimizationLevel::Roundtrip
      || test.jump != start
      || start < test.fallthrough()
      || start >= end
      || lift.plain_jump_target(test.last + 1)? != start
      || lift.plain_jump_target(start - 1)? != start
    {
      return None;
    }
    // The last term can have coincident exits. The ordinary condition
    // reducer stops just before it to preserve independent empty arms.
    if test.fallthrough() < start && lift.next_guard_test(test.fallthrough(), start)? + 2 != start {
      return None;
    }

    let setup = test.predicate.setup()?;
    let tested = setup.start..start - 2;
    let mut prepared = lift.graph.linear_writes(setup.clone())?;
    // A previous choice can deliver an operand at the start of this
    // block. Its output is known even when its arms used different
    // scratch registers.
    for stmt in prefix.iter().rev() {
      let Stmt::Set(targets, _) = stmt else { break };
      let Some(origin) = targets.range() else { break };
      if origin.start >= setup.start {
        continue;
      }
      if origin.end == setup.start && !lift.has_external_entry(origin.start, setup.end + 1) {
        if let [Expr::Reg(slot_index)] = targets.as_slice() {
          prepared |= slot(*slot_index);
        }
      }
      break;
    }
    prepared &= !lift.captured_at(start);
    let first = lift.graph.lift(start).ok()?;
    let (value, operand_end, consumer_end) = if let Operation::Store(store) = first.operation {
      let changed = lift.graph.possible_writes(test.first..start)?;
      let unchanged = AnalyzeUnchangedTarget {
        prepared: prepared & !changed,
        at_entry: setup.start == 0,
        store: start,
        end,
      };
      if let Some(target) = unchanged.analyze((lift, prefix)) {
        return (!lift.has_external_entry(test.first, target.continuation)).then_some(
          RejoinedWrite {
            operand: start..start,
            value: Value::Unchanged(target.register),
          },
        );
      }
      let address = store.target_reads()
        & prepared
        & !changed
        & !(lift.live_at(first.end) | lift.captured_at(start));
      let consumer = if address != Registers::EMPTY
        || lift
          .target_precedes_test(prefix, &tested, store, start, changed)
          .is_some()
      {
        first.end
      } else {
        let prior = lift.graph.at(first.end)?;
        let source = staged_store(prior.operation)?.source;
        if prior.end > end
          || !(prepared & !changed).contains(source)
          || lift.live_at(prior.end).contains(source)
          || lift.graph.at(start)?.flow.reads & !Registers::below(source) != Registers::EMPTY
        {
          return None;
        }
        prior.end
      };
      (Value::Direct(store), first.end, consumer)
    } else {
      let mut operand = StagedOperand::begin(lift, prefix, setup.end, prepared, first, end)?;
      let consumer = operand.follow(lift, end, &tested)?;
      (Value::Staged(operand.result), operand.end, consumer)
    };
    (!lift.has_external_entry(test.first, consumer_end)).then_some(RejoinedWrite {
      operand: start..operand_end,
      value,
    })
  }
}

// Track the result independently of the other operands in the frame.
// A constructor can keep writing fields without replacing its register.
struct StagedOperand<'a> {
  prefix: &'a [Stmt],
  result: usize,
  end: usize,
  constructor: bool,
  prepared: Registers,
  changed: Registers,
}

impl<'a> StagedOperand<'a> {
  fn begin(
    lift: &Lift<'_>,
    prefix: &'a [Stmt],
    test: usize,
    prepared: Registers,
    first: BlockInstruction<'_>,
    end: usize,
  ) -> Option<Self> {
    let (result, continuation) = match first.operation {
      Operation::Test(_) | Operation::TestSet(_) => {
        let region =
          AnalyzeValueRegion::new(&lift.graph, lift.blocks.as_ref()).analyze(first.pc..end)?;
        (region.result, region.continuation)
      }
      Operation::Closure { target, .. } => (target, first.end),
      _ if first.operation.open_result().is_some() || first.exit != Exit::Next => return None,
      _ => (first.value_destination()?, first.end),
    };
    Some(Self {
      prefix,
      result,
      end: continuation,
      constructor: matches!(first.operation, Operation::NewTable { .. }),
      prepared,
      changed: lift.graph.possible_writes(test..continuation)?,
    })
  }

  fn available(&self) -> Registers {
    self.prepared & !self.changed
  }

  fn staged_consumer(&self, lift: &Lift<'_>, end: usize, tested: &Range<usize>) -> Option<usize> {
    // The test can belong to an early RHS even when its own destination
    // has no name. Every target of a parallel assignment precedes it.
    let staged = AnalyzeStagedResult {
      result: self.result,
      end,
    };
    if let Some(stores) = staged.analyze((lift, self.end)) {
      // The next lower store can consume an earlier operand that
      // remained available throughout the test and its fallback.
      if stores.end < end
        && lift
          .graph
          .at(stores.end)
          .and_then(|step| staged_store(step.operation))
          .is_some_and(|store| {
            store.source + 1 == self.result
              && self.available().contains(store.source)
              && !(lift.captured_at(stores.end) | lift.live_at(stores.end + 1))
                .contains(store.source)
          })
      {
        return Some(stores.end + 1);
      }
      let mut changed = self.changed | lift.graph.possible_writes(self.end..stores.start)?;
      for step in lift.graph.lift_block(stores.clone()) {
        let step = step.ok()?;
        if let Operation::Store(store) = step.operation {
          if lift
            .target_precedes_test(self.prefix, tested, store, step.pc, changed)
            .is_some()
          {
            return Some(stores.end);
          }
        }
        changed |= lift.graph.at(step.pc)?.possible_writes();
      }
    }
    None
  }

  fn follow(&mut self, lift: &Lift<'_>, end: usize, tested: &Range<usize>) -> Option<usize> {
    if let Some(consumer) = self.staged_consumer(lift, end, tested) {
      return Some(consumer);
    }
    let mut pc = self.end;
    while pc < end {
      let step = lift.graph.lift(pc).ok()?;
      let instruction = lift.graph.at(pc)?;
      pc = step.end;
      if pc > end {
        return None;
      }
      if instruction.flow.reads.contains(self.result) {
        // A lookup or call can feed a choice in its own slot. Follow
        // that value through the join before looking for the consumer.
        if step.pc == self.end
          && matches!(step.operation, Operation::Test(_) | Operation::TestSet(_))
        {
          let region =
            AnalyzeValueRegion::new(&lift.graph, lift.blocks.as_ref()).analyze(self.end..end)?;
          if region.result != self.result || region.continuation <= self.end {
            return None;
          }
          self.changed |= lift.graph.possible_writes(self.end..region.continuation)?;
          self.end = region.continuation;
          self.constructor = false;
          if let Some(consumer) = self.staged_consumer(lift, end, tested) {
            return Some(consumer);
          }
          pc = self.end;
          continue;
        }
        if !self.extend(lift, &step) {
          self.verify_consumer(lift, &step, tested)?;
          return Some(step.end);
        }
      } else if self.end == step.pc
        && staged_store(step.operation).is_some_and(|store| {
          // The final RHS can be written directly into a lower local.
          // The remaining stores pop previously staged values in reverse.
          store.source > self.result
            && self.available().contains(store.source)
            && !(lift.live_at(step.end) | lift.captured_at(step.pc)).contains(store.source)
        })
      {
        return Some(step.end);
      } else {
        // A later operand may itself start with a test whose exits rejoin.
        if matches!(step.operation, Operation::Test(_))
          && lift.plain_jump_target(step.end) == Some(step.end + 1)
        {
          continue;
        }
        if instruction.possible_writes().contains(self.result) {
          return None;
        }
      }
      self.changed |= instruction.fallthrough_writes()?;
    }
    None
  }

  fn extend(&mut self, lift: &Lift<'_>, step: &BlockInstruction<'_>) -> bool {
    let fills_table = match step.operation {
      Operation::List(batch) => self.constructor && batch.table == self.result,
      Operation::Store(Store::Field { table, .. }) => self.constructor && table == self.result,
      _ => false,
    };
    if !fills_table {
      let Some(dst) = step.value_destination() else {
        return false;
      };
      // A logical operand is adjusted to one result. A call with open
      // results cannot be hidden in the right side of 'or'.
      if step.operation.open_result().is_some()
        || dst > self.result
        || dst < self.result
          && (!matches!(step.operation, Operation::Load { .. })
            || (lift.live_at(step.end) | lift.captured_at(step.pc)).contains(self.result))
      {
        return false;
      }
      self.result = dst;
      self.constructor = false;
    }
    self.end = step.end;
    true
  }

  fn verify_consumer(
    &self,
    lift: &Lift<'_>,
    step: &BlockInstruction<'_>,
    tested: &Range<usize>,
  ) -> Option<()> {
    let result = self.result;
    let flow = lift.graph.at(step.pc)?.flow;
    if lift.captured_at(step.pc).contains(result)
      || flow
        .successors
        .iter()
        .flatten()
        .any(|(next, writes)| !writes.contains(result) && lift.live_at(*next).contains(result))
    {
      return None;
    }
    let first = match step.operation {
      Operation::Store(store) if staged_store(step.operation)?.source == result => {
        return lift.target_precedes_test(self.prefix, tested, store, step.pc, self.changed);
      }
      Operation::Return(values) => values.first,
      Operation::Call { callee, .. } | Operation::TailCall { callee, .. } => callee,
      Operation::List(batch) => batch.table,
      _ => return None,
    };
    // The consumer reads a contiguous frame. At least one earlier slot
    // must still hold a value that was ready before the test.
    (first < result && self.available() & range(first, result) != Registers::EMPTY).then_some(())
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
      prefix,
      end: bounds.end,
    }
    .plan(self)?;
    let Range { start, end } = plan.operand;
    let mut write = match plan.value {
      Value::Direct(store) => {
        let mut statement = self.lift_store(store, start, bounds, prefix, None);
        if let Stmt::Set(_, values) = &mut statement {
          if let [Expr::Reg(r)] = values.as_slice() {
            values[0] = Expr::RetainedLocal(*r);
          }
        }
        statement
      }
      Value::Unchanged(param) => Stmt::assign(vec![Expr::Reg(param)], vec![Expr::Reg(param)]),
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
    let mut predicate = test.predicate.expr.clone();
    if test.fallthrough() < start {
      let (last, _) = self.inline_guard_operand(test.fallthrough(), start - 2, bounds.depth)?;
      predicate = binary("and", predicate, last);
    }
    let left = binary("and", predicate, Expr::Bool(false));
    *value = binary("or", left, std::mem::replace(value, Expr::Nil));
    Some(BranchStep::value(end, write))
  }
}
