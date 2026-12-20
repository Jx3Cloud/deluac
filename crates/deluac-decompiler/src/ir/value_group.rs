//! Plan short-circuit value groups in instruction order and preserve live outputs.
mod guard;

use super::assignments::ordered_store_source;
use super::frames::{AnalyzeAdjacentValueFrames, AnalyzeStagedResult, AnalyzeStoreRun};
use super::{
  binary, invert_guard, negate, retain_local_operand, Expr, Lift, OptimizationLevel, Stmt,
};
use crate::bytecode::{
  Arity, BlockInstruction, Op, Operand, Operation, RegisterValue, Store, Values,
};
use crate::dialect::CloseMode;
use crate::pass::{Analyze, Plan, Transform};
use crate::registers::{slot, Registers};
use crate::structure::{AnalyzeValueRegion, ValueRegion, ValueTerm, ValueTest};
use std::ops::Range;

pub(super) struct PlanValueGroup;

pub(super) struct AnalyzeTestSetBinding;

impl Analyze<(&Lift<'_>, usize, usize)> for AnalyzeTestSetBinding {
  type Facts = Option<usize>;

  fn analyze(&self, (lift, test, join): (&Lift<'_>, usize, usize)) -> Self::Facts {
    if lift.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let copy = lift.test_set_for_lift(test)?.copy;
    let (dst, source) = (copy.destination, copy.source);
    if lift
      .blocks
      .as_ref()
      .is_some_and(|graph| graph.receives_test_copy(test, source))
    {
      return Some(source);
    }
    if source >= dst || join <= test + 2 {
      return None;
    }
    // The compiler uses TEST when the tested value is already in the
    // result slot. A copy into a separate consumer frame can require the
    // source to remain a binding during source simplification.
    let next = lift.graph.lift(join).ok()?;
    let reads_choice = match next.operation {
      // A field or method can consume the choice as its receiver.
      // Keep the source separate even if the field is stored lower.
      Operation::Load {
        destination,
        value: RegisterValue::Field { table, .. },
      }
      | Operation::Method {
        destination,
        receiver: table,
        ..
      } => destination <= dst && table == dst,
      Operation::Return(Values {
        first,
        count: Arity::Fixed(1),
      }) => first == dst,
      Operation::Store(
        Store::Global { source: input, .. } | Store::Upvalue { source: input, .. },
      ) => input == dst,
      Operation::Store(Store::Field { table, key, value }) => {
        table < source && (key == Operand::Register(dst) || value == Operand::Register(dst))
      }
      Operation::Store(Store::UpvalueField { key, value, .. }) => {
        key == Operand::Register(dst) || value == Operand::Register(dst)
      }
      Operation::Load {
        value: RegisterValue::Unary { register, .. },
        ..
      } => register == dst,
      // An argument can select an earlier local. Inlining its producer
      // here would move it above the callee and lose the TESTSET copy.
      Operation::Call {
        callee, arguments, ..
      }
      | Operation::TailCall { callee, arguments } => {
        let Values {
          first,
          count: Arity::Fixed(count),
        } = arguments
        else {
          return None;
        };
        source < callee && (first..first + count).contains(&dst)
      }
      Operation::List(batch) => source < batch.table && batch.reads_fixed_operand(dst),
      Operation::Load {
        destination,
        value: RegisterValue::Arithmetic { left, right, .. },
      } => {
        destination < source
          && dst == source + 1
          && (left == Operand::Register(dst) || right == Operand::Register(dst))
      }
      Operation::Load {
        value: RegisterValue::Concat { first, last },
        ..
      } => source < first && first < dst && dst <= last,
      _ => false,
    };
    (reads_choice || lift.choice_starts_frame(next, dst)).then_some(source)
  }
}

impl Lift<'_> {
  pub(super) fn choice_starts_frame(&self, next: BlockInstruction<'_>, base: usize) -> bool {
    next.value_destination() == Some(base + 1)
      && self.live_at(next.end).contains(base)
      && self
        .graph
        .at(next.pc)
        .is_some_and(|step| step.flow.reads & !Registers::below(base) == Registers::EMPTY)
  }
}

pub(super) struct ValueGroupInput<'lift, 'code> {
  pub lift: &'lift mut Lift<'code>,
  pub region: ValueRegion,
  pub end: usize,
  pub depth: usize,
  pub operand_results: Registers,
}

pub(super) struct ValueGroupPlan {
  result: usize,
  origin: super::write::WriteOrigin,
  group: ValueGroup,
}

pub(super) struct LiftValueGroup;

pub(super) struct LiftedValueGroup {
  pub instructions: Range<usize>,
  pub statement: Stmt,
}

impl Transform<ValueGroupPlan> for LiftValueGroup {
  type Output = LiftedValueGroup;

  fn apply(&self, plan: ValueGroupPlan) -> Self::Output {
    LiftedValueGroup {
      instructions: plan.group.instructions,
      statement: Stmt::assign(vec![Expr::Reg(plan.result)], vec![plan.group.value])
        .with_write_origin(plan.origin),
    }
  }
}

impl Plan<ValueGroupInput<'_, '_>> for PlanValueGroup {
  type Output = Option<ValueGroupPlan>;

  fn plan(&self, input: ValueGroupInput<'_, '_>) -> Self::Output {
    let ValueGroupInput {
      lift,
      region,
      end,
      depth,
      operand_results,
    } = input;
    let first = region.terms.first()?.setup.start;
    let dst = region.result;
    let join = region.continuation;
    let stored_test = matches!(lift.ins(join), Some((Op::Test, test, ..)) if test == dst);
    let operand = join == end && operand_results.contains(dst)
      // An inner choice can supply the receiver of a method or another
      // operation inside this operand, before the final test reads it.
      || join < end && operand_results != Registers::EMPTY
        && lift.live_at(join).contains(dst)
      || join + 1 == end && lift.tests_choice_field(join, dst)
      // A comparison can consume the result before the loop body
      // starts. Keep the short circuit in the loop condition.
      || join + 1 < end
        && matches!(lift.ins(join), Some((Op::Eq | Op::Lt | Op::Le, _, left, right, _)) if left == dst || right == dst)
        && lift.dead_on_edges(join, slot(dst))
      || AnalyzeValueRegion::new(&lift.graph, lift.blocks.as_ref())
        .is_fixed_argument(join, end, dst)
      || join < end
        && lift.optimization == OptimizationLevel::Roundtrip
        && matches!(lift.ins(join), Some((Op::GetTable, into, table, key, _))
          if into < dst && table < dst && key == dst)
        && !(lift.live_at(join + 1) | lift.captured_at(join)).contains(dst);

    let single_test_in_place = matches!(
      region.terms.as_slice(),
      [ValueTerm {
        test: ValueTest::Register {
          on_jump_copy: None,
          ..
        },
        ..
      }]
    );
    // An in-place choice jumps to the end of the arm. An explicit if
    // threads its jump through the next jump or closes locals itself.
    let direct_arm_join = region.terms.last().is_some_and(|term| {
      term.taken == join
        && matches!(term.test, ValueTest::Register { source, on_jump_copy: None, .. } if source == dst)
    }) && !region.has_boolean_tail
      && lift.optimization == OptimizationLevel::Roundtrip
      && ((join == end || join + 1 == end)
        && lift
          .plain_jump_target(join)
          .is_some_and(|after| after > join + 1 || after <= first)
        || matches!(lift.ins(join), Some((Op::Close, close, ..)) if close > dst)
          && lift.f.compiler.closes == CloseMode::Jump
          && lift.plain_jump_target(first + 1) == Some(join));
    let staged_store = single_test_in_place
      && (AnalyzeStagedResult { result: dst, end })
        .analyze((&*lift, join))
        .is_some();
    let ordered_store = single_test_in_place
      && lift.optimization == OptimizationLevel::Roundtrip
      && ordered_store_source(lift, first..join) == Some(dst);
    // For "local v = x or t[k]" the upvalue receiver can reuse v.
    // In "if not v then v = t[k] end" it must be above the live v,
    // even if normalization redirects both lookups to the same slot.
    let key = region.fallback.start;
    let receiver = (single_test_in_place
      && lift.optimization == OptimizationLevel::Roundtrip
      && region.fallback.len() == 2
      && matches!(lift.ins(key + 1), Some((Op::GetTabUp, table, _, slot, _))
        if table == dst && slot == dst + 1 && lift.graph.value_destination(key) == Some(slot)))
    .then(|| lift.f.code[key + 1].upvalue_receiver())
    .flatten();
    if receiver.is_some_and(|reg| reg > dst) {
      return None;
    }
    // The next operand frame can show that an unread fallback result
    // still reserves a local.
    let reserved_result = single_test_in_place
      && !stored_test
      && lift.optimization == OptimizationLevel::Roundtrip
      && join < end
      && (receiver == Some(dst)
        || !lift.live_at(join).contains(dst) && lift.fallback_reserves_slot(join, end, dst)
        || lift.all_captures.contains(dst)
          && matches!(lift.ins(join), Some((Op::Closure, base, ..)) if base == dst + 1));
    if dst >= lift.f.signature.stack as usize
      || lift.crosses_loop_header(first, join)
      || lift.materialized_fallback_binding(first, end).is_some()
      || (single_test_in_place || matches!(lift.ins(first + 2), Some((Op::Not, ..))))
        && lift.guard_updates_initialized_local(first) == Some(dst)
      || (!operand && lift.discarded_guard_result(&region, end))
      || (!region.has_boolean_tail
        && single_test_in_place
        && !stored_test
        && !reserved_result
        && !direct_arm_join
        && !operand
        && !staged_store
        && !ordered_store)
      || ((region.has_boolean_tail
        || single_test_in_place
        || region.terms.iter().any(ValueTerm::rejoins))
        && lift.has_external_entry(first, join))
    {
      return None;
    }
    let retained = direct_arm_join
      .then_some(dst)
      .or_else(|| AnalyzeTestSetBinding.analyze((&*lift, first, join)))
      .or_else(|| tested_store_binding(lift, &region))
      .or_else(|| tested_choice_reassignment(lift, &region));
    // A test of an in-place concatenation selects the value its operand
    // just produced. The fallback can reuse that frame for another value.
    let keeps_old_value = region.terms.iter().any(|term| {
      term.taken == join
        && matches!(term.test,
          ValueTest::Register { source, on_jump_copy: None, .. } if source == dst)
        && !term.setup.clone().last().is_some_and(|producer| {
          matches!(lift.graph.lift(producer).map(|instruction| instruction.operation),
            Ok(Operation::Load { destination, value: RegisterValue::Concat { first, .. } })
            if destination == dst && first == dst)
        })
    });
    Self::build(
      lift,
      &region,
      depth,
      retained,
      keeps_old_value && !direct_arm_join,
    )
  }
}

impl PlanValueGroup {
  fn build(
    lift: &mut Lift<'_>,
    region: &ValueRegion,
    depth: usize,
    retained: Option<usize>,
    keeps_old_value: bool,
  ) -> Option<ValueGroupPlan> {
    let first = region.terms.first()?.setup.start;
    let dst = region.result;
    let join = region.continuation;
    let context = ValueGroupContext {
      dst,
      join,
      captured: lift.captured_at(first),
      depth,
      fallback: &region.fallback,
      terms: &region.terms,
    };
    let operands = region
      .terms
      .iter()
      .map(|term| context.plan_operand(lift, term, retained.filter(|_| term.setup.end == first)))
      .collect::<Option<Vec<_>>>()?;
    let fallback = context.plan_fallback(lift, keeps_old_value)?;
    // The fallback starts above active locals even when none of
    // the tests needs a temporary. A frame at the destination ends
    // its old binding. A higher frame can end a neighboring binding.
    let mut inputs = fallback
      .value
      .frame_base()
      .filter(|&base| base >= dst)
      .map_or(Registers::EMPTY, slot);
    let group = guard::assemble(region, operands, fallback)?;
    for term in &region.terms {
      inputs |= lift.graph.at(term.setup.end)?.flow.reads;
    }
    let origin = lift.write_origin(group.instructions.clone(), inputs, Some(dst));
    Some(ValueGroupPlan {
      result: dst,
      origin,
      group,
    })
  }
}

impl Lift<'_> {
  pub(super) fn skipped_boolean_operand(
    &mut self,
    start: usize,
    join: usize,
    dst: usize,
    depth: usize,
  ) -> Option<Expr> {
    if let Some(region) =
      AnalyzeValueRegion::new(&self.graph, self.blocks.as_ref()).skipped_operand(start..join)
    {
      if region.result != dst || region.continuation != join {
        return None;
      }
      return Some(
        PlanValueGroup::build(self, &region, depth, None, false)?
          .group
          .value,
      );
    }
    // A comparison can use the pair of loads itself. Other values
    // have a jump over both loads after their final producer.
    let stop = if self.plain_jump_target(join - 3) == Some(join) {
      join - 3
    } else {
      join
    };
    let (value, writes) = self.inline_operand(start, stop, Expr::Reg(dst), depth)?;
    (writes.contains(dst)
      && writes & self.captured_at(start) == Registers::EMPTY
      && writes & !slot(dst) & self.live_at(join) == Registers::EMPTY)
      .then_some(value)
  }
}

fn tested_store_binding(lift: &Lift<'_>, region: &ValueRegion) -> Option<usize> {
  if lift.optimization != OptimizationLevel::Roundtrip {
    return None;
  }
  let term = region.terms.first()?;
  let ValueTest::Register {
    source,
    on_jump_copy: None,
    ..
  } = term.test
  else {
    return None;
  };
  if !term.setup.is_empty() || term.taken == region.continuation || source == region.result {
    return None;
  }
  if lift
    .blocks
    .as_ref()
    .is_some_and(|graph| graph.receives_test_copy(term.setup.end, source))
  {
    return Some(source);
  }
  // A comparison just materialized as a pair of LOADBOOL instructions
  // has a binding of its own. A parallel assignment may prepare another
  // operand between that binding and its test.
  let test = term.setup.end;
  let after = if test > 0 && lift.graph.value_destination(test - 1) == Some(source + 1) {
    test - 1
  } else {
    test
  };
  if after >= 2
    && lift.graph.lift(after - 1).ok()?.boolean_load(true, false) == Some(source)
    && lift.graph.lift(after - 2).ok()?.boolean_load(false, true) == Some(source)
  {
    return Some(source);
  }
  let store = lift.graph.lift(region.continuation).ok()?;
  if (lift.f.argument_slots()..region.result).contains(&source)
    && matches!(store.operation, Operation::Return(Values {
    first, count: Arity::Fixed(1),
  }) if first == region.result)
  {
    return Some(source);
  }
  // A truth test can read a local while both values of a later choice
  // use the temporary that the store consumes above that local.
  (source < region.result
    && matches!(store.operation,
      Operation::Store(Store::Global { source, .. } | Store::Upvalue { source, .. })
      | Operation::Store(Store::Field { value: Operand::Register(source), .. })
        if source == region.result))
  .then_some(source)
}

fn tested_choice_reassignment(lift: &Lift<'_>, region: &ValueRegion) -> Option<usize> {
  let (term, rest) = region.terms.split_first()?;
  let ValueTest::Register {
    source,
    on_jump_copy: None,
    ..
  } = term.test
  else {
    return None;
  };
  // The first test can also guard a write to a lower slot. Its taken
  // edge then selects the fallback, instead of supplying the result.
  let in_place = source == region.result && term.taken == region.continuation;
  let copied_down = source > region.result && term.taken != region.continuation && !rest.is_empty();
  if !term.setup.is_empty() || !(in_place || copied_down) {
    return None;
  }
  if rest.is_empty() {
    return (region.fallback.len() == 1 && lift.test_reads_stored_choice(term.setup.end, source))
      .then_some(source);
  }
  // A fallback copied back from the next slot needs the tested local
  // to stay allocated. A gap can hold another declaration in the arm.
  (lift.optimization == OptimizationLevel::Roundtrip
    && rest.iter().any(|other| {
      other.taken == region.continuation
        && matches!(other.test, ValueTest::Register { on_jump_copy: Some(copy), .. }
          if copy.source == source + 1 && copy.destination == region.result)
    }))
  .then_some(source)
}

struct ValueGroupContext<'a> {
  dst: usize,
  join: usize,
  captured: Registers,
  depth: usize,
  fallback: &'a Range<usize>,
  terms: &'a [ValueTerm],
}

impl ValueGroupContext<'_> {
  fn plan_operand(
    &self,
    lift: &mut Lift<'_>,
    term: &ValueTerm,
    retained: Option<usize>,
  ) -> Option<ValueGroup> {
    let Self {
      dst,
      join,
      captured,
      depth,
      fallback,
      ..
    } = *self;
    if term.rejoins() {
      // Both exits reach the next operand. Preserve the evaluation and
      // short-circuit order without using the tested value as the result.
      let (predicate, _) = lift.inline_guard_operand(term.setup.start, term.setup.end, depth)?;
      return Some(ValueGroup {
        instructions: term.setup.start..term.skipped,
        yes: join,
        no: term.skipped,
        value: binary("and", predicate, Expr::Bool(false)),
        live_hidden_writes: Registers::EMPTY,
      });
    }
    let (mut operand, mut jump_on_true) =
      lift.value_test_operand(term, dst, fallback, join, retained)?;
    if let Some(truth) = self.literal_guard_truth(term) {
      if jump_on_true != truth {
        operand = negate(operand);
        jump_on_true = truth;
      }
    }
    let (value, writes) = lift.inline_operand(term.setup.start, term.setup.end, operand, depth)?;
    let copied = term.test.copied_slot().map_or(Registers::EMPTY, slot);
    let on_jump = writes | copied;
    if on_jump & captured != Registers::EMPTY {
      return None;
    }
    let hidden_on_jump = if term.taken == join {
      on_jump & !slot(dst)
    } else {
      on_jump
    };
    let live_hidden_writes =
      lift.live_subset(term.skipped, writes) | lift.live_subset(term.taken, hidden_on_jump);
    let target = if term.literal_on_jump.is_some() {
      join
    } else {
      term.taken
    };
    let (yes, no) = if jump_on_true {
      (target, term.skipped)
    } else {
      (term.skipped, target)
    };
    Some(ValueGroup {
      instructions: term.setup.start..term.skipped,
      yes,
      no,
      value,
      live_hidden_writes,
    })
  }

  fn literal_guard_truth(&self, term: &ValueTerm) -> Option<bool> {
    // These edges select the literal or its fallback. A TESTSET edge can
    // instead return the tested value, so preserve its original polarity.
    if term.test.copied_slot().is_some() {
      return None;
    }
    self
      .terms
      .iter()
      .filter_map(|term| term.true_operand.as_ref())
      .find_map(|literal| {
        if term.taken == literal.start {
          Some(true)
        } else if term.taken == literal.end {
          Some(false)
        } else {
          None
        }
      })
  }

  fn plan_fallback(&self, lift: &mut Lift<'_>, keeps_old_value: bool) -> Option<ValueGroup> {
    let dst = self.dst;
    let join = self.join;
    let result = slot(dst);
    let (start, fallback_end) = (self.fallback.start, self.fallback.end);
    let (value, writes) = lift.inline_operand(start, fallback_end, Expr::Reg(dst), self.depth)?;
    if writes & result == Registers::EMPTY || writes & self.captured != Registers::EMPTY {
      return None;
    }
    if keeps_old_value
      && lift.write_inputs_above(fallback_end - 1, dst) & writes != Registers::EMPTY
      // SETLIST consumes a temporary in the constructor frame. The
      // fallback can use higher registers to compute that list entry.
      && !matches!(lift.graph.lift(join).map(|instruction| instruction.operation),
        Ok(Operation::List(batch)) if batch.reads_fixed_operand(dst))
      // An in-place receiver choice can use the next slot for a
      // computed key and return the field in the receiver slot.
      && !matches!(lift.ins(fallback_end - 1), Some((Op::GetTable, into, table, key, _))
        if into == dst && table == dst && key == dst + 1)
      // Calls, constructors and concatenations starting at the result
      // slot own the operand slots above that destination.
      && value.frame_base() != Some(dst)
      // A TESTSET from an earlier alternative proves the result slot
      // belongs to this expression. A later test can keep the old value
      // in place. The final NOT can likewise read the operand staged
      // just above the result. Losing the TESTSET also loses its write.
      && !((value.frame_base() == Some(dst + 1)
        || matches!(value, Expr::Unary(super::UnaryOp::Not | super::UnaryOp::MaterializedNot, _))
          && writes.contains(dst + 1))
        && self.terms.iter().any(|term| term.taken == join && matches!(term.test,
          ValueTest::Register { on_jump_copy: Some(copy), .. } if copy.destination == dst)))
    {
      // Keep updates distinct when the fallback uses temporaries above
      // the slot holding the selected value.
      return None;
    }
    Some(ValueGroup {
      instructions: start..join,
      yes: join,
      no: join,
      value,
      live_hidden_writes: lift.live_subset(join, writes & !result),
    })
  }
}

impl Lift<'_> {
  pub(super) fn materialized_fallback_binding(&self, test: usize, end: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (Op::Test, local, _, 1, _) = self.ins(test)? else {
      return None;
    };
    let join = self.plain_jump_target(test + 1)?;
    if join > end || join < test + 6 {
      return None;
    }
    let copy = self.test_set_for_lift(join - 3)?;
    if copy.copy.destination != local
      || copy.copy.source != local + 1
      || copy.jump_on_truthy() != Some(true)
      || self.plain_jump_target(join - 2) != Some(join)
      || !matches!(self.ins(join - 1), Some((Op::LoadK, into, ..)) if into == local)
      || self.graph.value_destination(test.checked_sub(1)?) != Some(local)
    {
      return None;
    }
    // Earlier terms branch to this test, while the fallback copies its
    // result down into the slot that the test already reads.
    (test.saturating_sub(16)..test - 1)
      .any(|earlier| {
        matches!(self.ins(earlier), Some((Op::Test, tested, _, 0, _)) if tested == local)
          && self.plain_jump_target(earlier + 1) == Some(test)
      })
      .then_some(local)
  }

  pub(super) fn test_reads_stored_choice(&self, test: usize, source: usize) -> bool {
    if self.optimization != OptimizationLevel::Roundtrip {
      return false;
    }
    let Some(earlier) = test.checked_sub(3) else {
      return false;
    };
    // Both paths of the preceding choice write the tested slot before
    // the next guard. Inlining would lose the copy on the taken edge.
    self
      .test_set_for_lift(earlier)
      .is_some_and(|test| test.copy.destination == source)
      && self.target(earlier + 1) == Some(test)
      && self
        .graph
        .at(earlier + 2)
        .is_some_and(|fallback| fallback.flow.successors == [Some((test, slot(source))), None])
      && !self.has_external_entry(earlier, test + 1)
  }

  fn discarded_guard_result(&self, region: &ValueRegion, end: usize) -> bool {
    let dst = region.result;
    let join = region.continuation;
    // A sequence of tests can use the same scratch slot without
    // producing a local. Keep these paths as a guard when the next
    // operand frame starts at that slot and the result is dead.
    !region.has_boolean_tail
      && region.terms.len() > 1
      && join < end
      && region.terms.iter().all(|term| {
        matches!(term.test, ValueTest::Register {
          source, on_jump_copy: None, ..
        } if source == dst)
      })
      && !self.live_at(join).contains(dst)
      && !self.captured_at(join).contains(dst)
      && (self.prepared_value_base(join, end) == Some(dst)
        || self.assignment_reuse_base(join, end, false) == Some(dst))
  }

  fn value_test_operand(
    &self,
    term: &ValueTerm,
    dst: usize,
    fallback: &std::ops::Range<usize>,
    join: usize,
    retained: Option<usize>,
  ) -> Option<(Expr, bool)> {
    let test = term.setup.end;
    let literal = term.literal_on_jump;
    match term.test {
      ValueTest::Register {
        source,
        on_jump_copy,
        jump_on_truthy,
      } => {
        let assigned = on_jump_copy.map_or(source, |copy| copy.destination);
        let slots = usize::from(self.f.signature.stack);
        if literal.is_some() && on_jump_copy.is_some()
          || term.taken == join && assigned != dst
          || source >= slots
          || assigned >= slots
        {
          return None;
        }
        if let Some(value) = literal {
          // An opposite TEST polarity supplies the outer NOT. A matching
          // polarity tests one term of a converted compound expression.
          let operand = retain_local_operand(source, dst);
          let tested = if value == jump_on_truthy {
            operand
          } else {
            negate(operand)
          };
          return Some((tested, value));
        }
        let operand = if retained == Some(source) {
          Expr::RetainedLocal(source)
        } else {
          Expr::Reg(source)
        };
        Some((operand, jump_on_truthy))
      }
      ValueTest::Comparison => {
        // The result is prepared above the comparison's existing locals.
        // A term with its own setup can also use temporary test operands.
        let base = if self.optimization == OptimizationLevel::Roundtrip
          && (fallback.end != join || term.setup.is_empty())
        {
          // In an assignment back to an existing local the selected
          // result can sit below both comparison operands. A later
          // operand's setup still identifies the first free slot.
          if term.setup.is_empty() {
            self.branch_frame(test).max(dst)
          } else {
            dst
          }
        } else {
          0
        };
        let predicate = self.predicate_with_base(test, base)?;
        match literal {
          Some(true) => Some((invert_guard(predicate), true)),
          Some(false) => Some((predicate, false)),
          None if term.taken < fallback.end => Some((predicate, false)),
          None => None,
        }
      }
    }
  }

  fn fallback_reserves_slot(&self, join: usize, end: usize, dst: usize) -> bool {
    let base = dst + 1;
    let start = AnalyzeStoreRun { end }.analyze((self, join)).next;
    if start >= end {
      return false;
    }
    if self.assignment_reuse_base(start, end, false) == Some(base)
      || self.prepared_value_base(start, end) == Some(base)
      || (AnalyzeAdjacentValueFrames { end }).analyze((self, start)) == Some(base)
    {
      return true;
    }
    // A numeric for also reserves its three hidden registers immediately
    // above the locals. Its control values can require operand setup.
    self.ins(start).is_some_and(|(op, first, ..)| {
      first == base
        && (op.is_plain_lookup() || matches!(op, Op::LoadK | Op::LoadBool) || op.is_operator())
    }) && (start + 1..end.min(start + 32))
      .find(|&pc| {
        self
          .graph
          .value_destination(pc)
          .is_none_or(|slot| slot < base)
      })
      .is_some_and(|prep| {
        matches!(self.ins(prep), Some((Op::ForPrep, first, ..)) if first == base)
          && self.target(prep).is_some_and(|latch| {
            (prep + 1..end).contains(&latch)
              && matches!(self.ins(latch), Some((Op::ForLoop, first, ..)) if first == base)
              && self.target(latch) == Some(prep + 1)
          })
      })
  }
}

struct ValueGroup {
  instructions: Range<usize>,
  yes: usize,
  no: usize,
  value: Expr,
  // Keep reads of hidden writes even when merging turns an operand's exit
  // into an internal edge of the larger group.
  live_hidden_writes: Registers,
}
impl ValueGroup {
  fn assemble(
    operands: Vec<Self>,
    terms: &[ValueTerm],
    fallback: Self,
    join: usize,
  ) -> Option<Self> {
    let mut groups = Vec::new();
    for (operand, term) in operands.into_iter().zip(terms) {
      operand.merge(&mut groups, term.literal_on_jump.is_none());
      let Some(instructions) = term.true_operand.clone() else {
        continue;
      };
      // The jump contributes a true value to its preceding test. The other
      // edge is where that test can still select the fallback.
      Self {
        no: instructions.end,
        instructions,
        yes: join,
        value: Expr::Bool(true),
        live_hidden_writes: Registers::EMPTY,
      }
      .merge(&mut groups, true);
    }
    fallback.merge(&mut groups, true);
    let group = groups.pop()?;
    (groups.is_empty()
      && group.yes == join
      && group.no == join
      && group.live_hidden_writes == Registers::EMPTY)
      .then_some(group)
  }

  fn merge(mut self, groups: &mut Vec<Self>, selects_operand: bool) {
    while let Some(left) = groups.last() {
      // A branch to the end of this test can select the next
      // operand without supplying the result. Restore its polarity
      // before grouping the guard with a short-circuit fallback.
      let start = self.instructions.start;
      let end = self.instructions.end;
      let (op, flip) = if left.yes == start && left.no == self.no {
        ("and", false)
      } else if left.no == start && left.yes == self.yes {
        ("or", false)
      } else if left.yes == start && left.no == end && self.yes == end && self.no != end {
        ("or", true)
      } else if selects_operand
        && left.no == start
        && left.yes == end
        && self.no == end
        && self.yes != end
      {
        // In "not a and b or c" the test of b supplies b itself.
        // A jump to LOADTRUE can instead negate the whole group.
        ("and", true)
      } else {
        break;
      };
      let left = groups.pop().unwrap();
      self.instructions.start = left.instructions.start;
      self.live_hidden_writes |= left.live_hidden_writes;
      self.value = binary(
        op,
        if flip {
          invert_guard(left.value)
        } else {
          left.value
        },
        self.value,
      );
    }
    groups.push(self);
  }
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::*;
  use crate::bytecode::{Arity, NormalizedPrototype, Operation};
  use crate::func::Chunk;
  use crate::pass::Analyze;
  use crate::structure::{AnalyzeValueRegion, ControlFlowGraph};
  use crate::TestResult;
  use deluac_vm::mlua::Lua;

  #[test]
  fn shared_literal_jumps_retain_each_test_and_the_fallback_frame() -> TestResult {
    let bytes = Lua::new()
      .load("return function(p, q, read) return p and true or q and true or read() end")
      .into_function()?
      .dump(true);
    let mut chunk = Chunk::decode(&bytes)?;
    let function = &mut chunk.main.children[0];
    // Lua 5.1.2 jumps over the remaining operands to a shared true load.
    // The bundled compiler emits two separate loads before its tests.
    let abc = |op: u32, a: u32, b: u32, c: u32| op | (a << 6) | (b << 23) | (c << 14);
    let jump = |n: u32| 22 | ((131_071 + n) << 14);
    function.code = vec![
      abc(26, 0, 0, 0),
      jump(1),
      jump(7),
      abc(26, 1, 0, 0),
      jump(1),
      jump(4),
      abc(0, 3, 2, 0),
      abc(28, 3, 1, 2),
      jump(2),
      abc(2, 3, 0, 1),
      abc(2, 3, 1, 0),
      abc(30, 3, 2, 0),
      abc(30, 0, 1, 0),
    ];
    let group = lift_test_group(function)?.expect("expected the two guarded literals");
    assert_eq!(group.instructions, 0..11);
    let Stmt::Set(targets, values) = group.statement else {
      panic!("expected one write");
    };
    assert_eq!(targets.temporary_base(&values), Some(3));
    let [Expr::Binary("or", tests, fallback, _)] = values.as_slice() else {
      panic!("expected a fallback after both tests");
    };
    assert!(matches!(fallback.as_ref(), Expr::Call(.., 3)));
    let Expr::Binary("or", first, second, _) = tests.as_ref() else {
      panic!("expected two ordered operands");
    };
    for (reg, operand) in [first, second].into_iter().enumerate() {
      assert!(
        matches!(operand.as_ref(), Expr::Binary("and", left, right, _)
        if **left == Expr::Reg(reg) && **right == Expr::Bool(true))
      );
    }
    Ok(())
  }

  #[test]
  fn larger_group_keeps_liveness_at_an_earlier_operand_exit() -> TestResult {
    let lua = Lua::new();
    let bytes = lua
      .load("return function(enabled, primary, fallback) return enabled and primary('arg') or fallback() end")
      .into_function()?
      .dump(true);
    let mut chunk = Chunk::decode(&bytes)?;
    let function = &mut chunk.main.children[0];
    let group = lift_test_group(function)?.expect("expected the original short-circuit group");
    assert_eq!(group.instructions.start, 0);
    let join = group.instructions.end;
    let normalized = NormalizedPrototype::from_function(function, 8)?;
    let lift = Lift::new(&normalized, OptimizationLevel::Roundtrip);
    let Operation::Return(returned) = lift.graph.lift(join)?.operation else {
      panic!("the group should end at its return");
    };
    assert_eq!(returned.count, Arity::Fixed(1));
    let argument = returned.first + 1;
    assert!(argument < usize::from(function.signature[3]));
    assert!(!lift.live_at(join).contains(argument));

    // Also return the earlier call's argument slot, making an otherwise
    // hidden write observable on the path from primary() to the join.
    function.code[join] += 1 << 23;
    let normalized = NormalizedPrototype::from_function(function, 8)?;
    let lift = Lift::new(&normalized, OptimizationLevel::Roundtrip);
    assert!(lift.live_at(join).contains(argument));
    assert!(lift_test_group(function)?.is_none());
    Ok(())
  }

  fn lift_test_group(function: &crate::func::Function) -> TestResult<Option<LiftedValueGroup>> {
    let normalized = NormalizedPrototype::from_function(function, 8)?;
    let mut lift = Lift::new(&normalized, OptimizationLevel::Roundtrip);
    lift.blocks = ControlFlowGraph::for_regions(&lift.graph);
    let end = function.code.len();
    let region = AnalyzeValueRegion::new(&lift.graph, lift.blocks.as_ref())
      .analyze(0..end)
      .expect("expected a graph region with a common result");
    Ok(
      PlanValueGroup
        .plan(ValueGroupInput {
          lift: &mut lift,
          region,
          end,
          depth: 0,
          operand_results: Registers::EMPTY,
        })
        .map(|plan| LiftValueGroup.apply(plan)),
    )
  }
}
