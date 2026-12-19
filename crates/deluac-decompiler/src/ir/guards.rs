//! Recognize a sequence of predicates with common true and false successors.
//! Operand preparation can move into a short-circuit expression only if its
//! temporary writes cannot be observed after either edge.
pub(super) mod bindings;
pub(super) mod loop_break;
mod operands;

use super::condition::{InlinedTest, TestFrame};
use super::frames::{
  AnalyzeFrameFrontier, AnalyzeInitializerFrame, AnalyzeStoreRun, AnalyzeTestedLocalFrame,
};
use super::lowering::{LowerOperandRegion, RegionInput};
use super::{binary, negate, Condition, Constant, Expr, Lift, OptimizationLevel, Stmt};
use crate::bytecode::{
  Arity, Comparison, Exit, Op, Operand, Operation, RegisterValue, Store, Test,
};
use crate::dialect::GotoMode;
use crate::pass::{Analyze, Transform};
use crate::registers::{range, slot, Registers};
use crate::structure::short_circuit::{GuardExpr, GuardReducer, ShortCircuit, MAX_GUARD_TERMS};

pub(super) const MAX_GUARD_SETUP: usize = 32;

struct AnalyzeTestedAssignment;

impl Analyze<(&Lift<'_>, usize)> for AnalyzeTestedAssignment {
  type Facts = Option<usize>;

  fn analyze(&self, (lift, test): (&Lift<'_>, usize)) -> Self::Facts {
    let tested = lift.graph.at(test)?.flow.reads;
    if let Some((Op::Test, source, ..)) = lift.ins(test) {
      if lift
        .blocks
        .as_ref()
        .is_some_and(|graph| graph.receives_test_copy(test, source))
      {
        return Some(source);
      }
    }
    if let Some(field) = field_loaded_before_nil(lift, test, tested) {
      return Some(field);
    }
    let mut inputs = tested;
    let mut setup_end = test;
    if let (Some(join), Some(first_tested)) =
      (lift.plain_jump_target(test + 1), tested.iter().next())
    {
      // The later term can read an assignment made before a chain of
      // direct tests on lower locals. Those tests share its skip target.
      for _ in 0..8 {
        let Some(earlier) = setup_end.checked_sub(2) else {
          break;
        };
        let Some(step) = lift.graph.at(earlier) else {
          break;
        };
        if !lift.ins(earlier).is_some_and(|(op, ..)| op.is_plain_test())
          || step.flow.reads & !Registers::below(first_tested) != Registers::EMPTY
          || lift.plain_jump_target(earlier + 1) != Some(join)
        {
          break;
        }
        setup_end = earlier;
      }
    }
    for pc in (setup_end.saturating_sub(MAX_GUARD_SETUP)..setup_end).rev() {
      let instruction = lift.graph.lift(pc).ok()?;
      let Operation::Load { destination, value } = instruction.operation else {
        break;
      };
      if instruction.exit != Exit::Next || !inputs.contains(destination) {
        break;
      }
      if tested.contains(destination) {
        let producer = match value {
          // A copy into a fresh slot followed by TEST uses a local.
          // Folding that copy into a choice would emit TESTSET instead.
          RegisterValue::Copy(source)
            if destination > source
              && pc + 1 == test
              && matches!(lift.ins(test), Some((Op::Test, slot, ..)) if slot == destination) =>
          {
            Some(pc)
          }
          RegisterValue::Copy(source) if destination < source => {
            call_producing_guard_result(lift, pc, source)
          }
          RegisterValue::Field { table, key }
            if destination < table
              && !matches!(key, Operand::Register(key) if key > destination) =>
          {
            // The call's receiver is temporary. The lookup writes
            // directly to the lower local tested by the condition.
            pc.checked_sub(1).filter(|&call| {
              lift.graph.lift(call).is_ok_and(|instruction| {
                instruction.end == pc
                  && matches!(instruction.operation,
                    Operation::Call { callee, results: Arity::Fixed(1), .. } if callee == table)
              })
            })
          }
          RegisterValue::Field {
            table,
            key: Operand::Register(key),
          } if destination < key && key < table => pc.checked_sub(1).filter(|&lookup| {
            // The lookup writes straight into the tested local while
            // borrowing the next slot for its captured receiver.
            matches!(lift.ins(lookup), Some((Op::GetUpval, into, ..)) if into == table)
          }),
          RegisterValue::Arithmetic { .. }
            if lift.local_arithmetic_reassignment(pc) == Some(destination) =>
          {
            pc.checked_sub(1)
          }
          _ => None,
        };
        // A join at the test can read the same local on either path.
        // Only the contiguous result writes need a single entry.
        if producer.is_some_and(|start| !lift.has_external_entry(start, test)) {
          return Some(destination);
        }
      }
      // The other comparison operand can be prepared after the assignment.
      // Trace those loads backward without crossing unrelated work.
      inputs = (inputs & !slot(destination)) | lift.graph.at(pc)?.flow.reads;
    }
    None
  }
}

fn field_loaded_before_nil(lift: &Lift<'_>, test: usize, tested: Registers) -> Option<usize> {
  let load = test.checked_sub(2)?;
  let (Op::GetTable, field, receiver, key, _) = lift.ins(load)? else {
    return None;
  };
  let (Op::LoadNil, first, last, ..) = lift.ins(load + 1)? else {
    return None;
  };
  // The clear opens a binding above the field. Keep the field local
  // through the comparison so the two initializers stay in order.
  (first == field + 1
    && first == last
    && receiver < field
    && (key < field || key >= 256)
    && tested.contains(field)
    && tested & !Registers::below(first) == Registers::EMPTY
    && lift.plain_jump_target(test + 1).is_some()
    && !lift.has_external_entry(load, test + 1))
  .then_some(field)
}

fn call_producing_guard_result(lift: &Lift<'_>, copy: usize, base: usize) -> Option<usize> {
  // The low temporary is the first result. Lua stores the higher results
  // into their targets in reverse order before copying the first one.
  for (offset, pc) in (0..copy).rev().enumerate() {
    let instruction = lift.graph.lift(pc).ok()?;
    let source = base + offset + 1;
    let stores_next = match instruction.operation {
      Operation::Call {
        callee,
        results: Arity::Fixed(count),
        ..
      } => return (callee == base && count == offset + 1).then_some(pc),
      Operation::Load {
        destination,
        value: RegisterValue::Copy(value),
      } => destination < base && value == source,
      Operation::Store(Store::Field { table, key, value }) => {
        table < base
          && !matches!(key, Operand::Register(key) if key >= base)
          && value == Operand::Register(source)
      }
      Operation::Store(
        Store::Upvalue { source: value, .. } | Store::Global { source: value, .. },
      ) => value == source,
      _ => false,
    };
    if instruction.exit != Exit::Next || !stores_next {
      break;
    }
  }
  None
}

impl Lift<'_> {
  fn comparison_operands(&self, pc: usize) -> Option<(usize, usize)> {
    let Operation::Test(Test::Compare { left, right, .. }) = self.graph.at(pc)?.operation else {
      return None;
    };
    Some((left.encoded(), right.encoded()))
  }

  // An elseif ladder is a sequence of sibling arms. The compiler ends each
  // successful arm with a jump to one continuation. Lift them at a common
  // nesting depth, even for an event handler with hundreds of clauses.
  pub(super) fn elseif_chain(
    &mut self,
    first: usize,
    end: usize,
    depth: usize,
    loop_exit: Option<usize>,
  ) -> Option<(usize, Stmt)> {
    let next_arm = |this: &Self, test| {
      // A reserved goto to the next instruction can be the first
      // statement of the else arm. Recover it before identifying
      // the ordinary jump over the arm.
      let mut next = this.target(test + 1)?;
      if next > test + 3
        && next <= end
        && this.f.code[next - 1].origin == crate::bytecode::WordOrigin::ReservedClose
        && this.plain_jump_target(next - 1) == Some(next)
        && this
          .plain_jump_target(next - 2)
          .is_some_and(|jump| jump > next)
      {
        next -= 1;
      }
      if next <= test + 2 || next >= end || this.ins(next - 1)?.0 != Op::Jmp {
        return None;
      }
      Some((next, this.target(next - 1)?))
    };
    let (_, join) = next_arm(self, first)?;
    // A nested loop can also jump to a terminal label. Keep the
    // label available until every branch that uses it has lifted.
    if join > end || self.active_iteration_label(join).is_some() {
      return None;
    }
    let mut clauses = Vec::new();
    let mut start = first;
    while let Some(test) = self.next_guard_test(start, join) {
      let Some((next, exit)) = next_arm(self, test) else {
        break;
      };
      // A jump to the false/true load pair belongs to a boolean
      // expression inside the final else, not another elseif.
      if matches!(self.ins(next), Some((Op::LoadBool, _, 0, 1, _))) {
        break;
      }
      if next >= join || exit != join || self.crosses_loop_header(start, test + 2) {
        break;
      }
      let Some(cond) = (if test == start {
        self.branch_predicate(test)
      } else {
        self.guard_operand(start, test, depth)
      }) else {
        break;
      };
      let stop = next - 1;
      if let Some((_, cond)) =
        loop_exit.and_then(|exit| self.guard_before_jump(test, next, stop - 1, exit, depth, &cond))
      {
        clauses.push((cond, stop - 1, stop));
      } else if let Some((_, cond)) = self.guard_before_jump(test, next, stop, join, depth, &cond) {
        clauses.push((cond, stop, stop));
      } else {
        clauses.push((self.condition(test, cond), test + 2, stop));
      }
      start = next;
    }
    if clauses.len() < 2 {
      return None;
    }
    let mut arms = Vec::with_capacity(clauses.len());
    for (mut cond, begin, stop) in clauses {
      if self
        .f
        .code
        .get(stop)
        .is_some_and(|w| w.origin == crate::bytecode::WordOrigin::ReservedClose)
      {
        cond.mark_explicit_skip(stop);
      }
      arms.push((cond, self.region(begin, stop, depth + 1, loop_exit)?));
    }
    Some((
      join,
      Stmt::ElseIf(arms, self.else_region(start, join, depth + 1, loop_exit)?),
    ))
  }

  fn guard_before_jump(
    &mut self,
    test: usize,
    next_arm: usize,
    jump: usize,
    exit: usize,
    depth: usize,
    first_condition: &Expr,
  ) -> Option<(usize, Condition)> {
    if self.optimization != OptimizationLevel::Roundtrip
      || jump <= test + 2
      || self.plain_jump_target(jump) != Some(exit)
      || self.has_external_entry(test, jump + 1)
    {
      return None;
    }
    // Earlier true edges can go straight to the destination of
    // the last jump, either a break or an empty arm's exit.
    let saved = self.attempt.checkpoint();
    let condition = self
      .join_guard_terms(
        test,
        jump,
        first_condition.clone(),
        |target| if target == exit { jump } else { target },
        next_arm,
        |lift, start, test| lift.inline_guard_operand(start, test, depth),
      )
      .filter(|(last, _)| last + 2 == jump && self.plain_jump_target(last + 1) == Some(next_arm));
    if condition.is_none() {
      self.attempt.restore(saved);
    }
    condition
  }

  pub(super) fn predicate(&self, pc: usize) -> Option<Expr> {
    self.predicate_with_base(pc, 0)
  }

  pub(super) fn branch_predicate(&self, pc: usize) -> Option<Expr> {
    self.predicate_with_base(pc, self.branch_frame(pc))
  }

  pub(super) fn branch_frame(&self, pc: usize) -> usize {
    let base = self
      .released_comparison_operand(pc)
      .or_else(|| self.released_comparison_setup(pc).map(|(_, base)| base))
      .or_else(|| {
        self
          .fallback_updates_local(pc)
          .or_else(|| self.materialized_fallback_binding(pc, self.f.code.len()))
          .or_else(|| self.guard_updates_initialized_local(pc))
          .map(|slot| slot + 1)
          .or_else(|| self.branch_value_base(pc))
          .or_else(|| self.frame_after_control_flow(pc))
      });
    let base = base.unwrap_or(0);
    let frame = AnalyzeTestedLocalFrame { base }.analyze((self, pc));
    frame.unwrap_or(base)
  }

  fn released_comparison_setup(&self, test: usize) -> Option<(usize, usize)> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let base = left.min(right);
    let high = left.max(right);
    let jump = self.plain_jump_target(test + 1)?;
    // A closure arm and the alternate declaration can both reuse
    // the comparison's frame. The other operand may be immediate
    // or occupy a separate register loaded just before the test.
    if base < 256
      && self.all_captures.contains(base)
      && jump > test + 2
      && self.graph.value_destination(jump) == Some(base)
      && matches!(self.ins(test+2),Some((Op::Closure, dst, ..)) if dst <= base)
    {
      let width = if high >= 256 { 1 } else { 2 };
      let begin = test.checked_sub(width)?;
      if matches!(self.ins(begin),Some((Op::GetGlobal | Op::GetTabUp | Op::GetUpval, into,..)) if into == base)
        && (width == 1
          || high == base + 1
            && matches!(self.ins(begin+1), Some((Op::LoadK,dst,..)) if dst == high))
        && self.dead_on_edges(test, range(base, base + width))
      {
        return Some((begin, base));
      }
    }
    let start = test.checked_sub(3)?;
    (left.max(right) == base + 1
      && self.all_captures & range(base, base + 2) != Registers::EMPTY
      && matches!(self.ins(start),Some((Op::GetUpval | Op::GetGlobal,dst,..)) if dst == base)
      && matches!(self.ins(start+1),Some((Op::GetTable,dst,src,key,_))
        if dst == base && src == base && key >= 256)
      && matches!(self.ins(start+2),Some((Op::GetUpval,dst,..)) if dst == base+1)
      && [test + 2, jump].iter().all(
        |&pc| matches!(self.ins(pc),Some((Op::GetUpval | Op::GetGlobal,dst,..)) if dst == base),
      )
      && self.dead_on_edges(test, range(base, base + 2)))
    .then_some((start, base))
  }

  fn released_comparison_operand(&self, test: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let result = left.max(right);
    let prior = test.checked_sub(1)?;
    let jump = self.plain_jump_target(test + 1)?;
    // Both successors use the highest comparison operand as a fresh slot.
    if result >= 256
      || left == right
      || jump <= test + 2
      || !matches!(self.ins(prior), Some((Op::GetUpval, into, ..)) if into == result)
      || !matches!(self.ins(test + 2), Some((Op::GetTable, into, table, ..))
        if into == result && table < result)
      || !self.dead_on_edges(test, slot(result))
    {
      return None;
    }
    let end = self.f.code.len();
    self
      .assignment_reuse_base(jump, end, false)
      .or_else(|| self.prepared_value_base(jump, end))
      .filter(|&base| base == result)
  }

  pub(super) fn guard_updates_initialized_local(&self, test: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (Op::Test, local, _, sense, _) = self.ins(test)? else {
      return None;
    };
    let start = test.checked_sub(1)?;
    let join = self.plain_jump_target(test + 1)?;
    // A guard skips a whole update. Its first operand is a separate
    // negated local, tested before the fallback is assigned.
    if matches!(self.ins(test + 2), Some((Op::Not, scratch, input, ..))
        if scratch == local + 1 && input < local)
      && matches!(self.ins(test + 3), Some((Op::Test, slot, ..)) if slot == local + 1)
      && (test + 5..join).contains(&self.plain_jump_target(test + 4)?)
      && self.graph.value_destination(start) == Some(local)
    {
      return Some(local);
    }
    if sense != 1 {
      return None;
    }
    let literal = matches!(self.ins(start), Some((Op::LoadK, into, ..)) if into == local)
      && join == test + 3
      && matches!(self.ins(test + 2), Some((Op::LoadK, into, ..)) if into == local);
    let closure = matches!(self.ins(start), Some((Op::Move, into, from, ..))
      if into == local && from < local)
      && self.graph.lift(test + 2).is_ok_and(|fallback| {
        matches!(fallback.operation, Operation::Closure { target, .. } if target == local)
          && fallback.end == join
          && self.graph.captures_in(fallback.pc..fallback.end) & !Registers::below(local)
            == Registers::EMPTY
      });
    // The next expression allocates above the slot initialized before
    // the test. Keep the fallback as a write to that local.
    ((literal || closure)
      && self.prepared_value_base(join, self.f.code.len()) == Some(local + 1)
      && !self.has_external_entry(start, join))
    .then_some(local)
  }

  fn fallback_updates_local(&self, test: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (Op::Test, dest, ..) = self.ins(test)? else {
      return None;
    };
    if self.ins(test + 1)?.0 != Op::Jmp {
      return None;
    }
    let start = test + 2;
    let last = self.target(test + 1)?.checked_sub(1)?;
    if last <= start || last - start >= MAX_GUARD_SETUP {
      return None;
    }
    let inputs = self.write_inputs_above(last, dest);
    if inputs == Registers::EMPTY {
      return None;
    }
    // The fallback prepares operands above the tested slot, then writes
    // the result back into that slot while the old value is still a local.
    let mut prepared = Registers::EMPTY;
    for pc in start..last {
      let result = self.graph.value_destination(pc)?;
      if result <= dest {
        return None;
      }
      prepared |= slot(result);
    }
    (inputs & prepared != Registers::EMPTY).then_some(dest)
  }

  fn frame_after_control_flow(&self, test: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let instruction = self.graph.lift(test).ok()?;
    if !matches!(instruction.operation, Operation::Test(_)) {
      return None;
    }
    let tested = self.graph.at(test)?.flow.reads;
    let lowest = tested.iter().next()?;
    let highest = tested.iter().last()?;
    let (taken, skipped) = instruction.exit.branch()?;
    let target = self.graph.lift(taken).ok()?;
    let dest = target.exit.jump()?;
    if !matches!(target.operation, Operation::Jump) || dest < skipped {
      return None;
    }
    // An allocation inside the fallthrough arm can prove that a tested
    // slot is a local even if the other edge leaves its scope.
    let arm = AnalyzeFrameFrontier {
      reserved: lowest,
      end: dest,
    };
    arm.analyze((self, &[skipped])).or_else(|| {
      (AnalyzeFrameFrontier {
        reserved: highest,
        end: self.f.code.len(),
      })
      .analyze((self, &[skipped, dest]))
    })
  }

  // Expressions prepared for a call, return or store use free slots. If
  // the fallthrough starts above a tested register, it can still be a local.
  pub(super) fn branch_value_base(&self, mut test: usize) -> Option<usize> {
    for _ in 0..8 {
      let start = test + 2;
      let jump = self.target(test + 1)?;
      // An empty arm leaves the next expression as evidence of the free slots.
      if jump == start {
        // Both edges can reuse the comparison's temporary for a literal.
        // A copied operand below that slot was already a local.
        if let (Some((Op::LoadBool, slot, ..)), Some((left, right))) =
          (self.ins(start), self.comparison_operands(test))
        {
          if left == slot || right == slot {
            return Some(slot);
          }
        }
        if self.optimization == OptimizationLevel::Roundtrip {
          return self
            .prepared_value_base(start, self.f.code.len())
            .or_else(|| self.continuing_base_after_stores(test, start));
        }
      }
      // A comparison of existing operands leaves the tested call slot intact.
      if self.optimization == OptimizationLevel::Roundtrip
        && start < jump
        && matches!((self.ins(test), test.checked_sub(1).and_then(|pc| self.ins(pc)), self.ins(start)),
          (Some((Op::Test, tested, ..)), Some((Op::Call, result, _, 2, _)), Some((Op::Eq | Op::Lt | Op::Le, _, left, right, _)))
            if tested == result && (left < tested || left >= 256) && (right < tested || right >= 256))
        && matches!(self.ins(start + 1), Some((Op::Jmp, ..)))
        && self.target(start + 1) == Some(jump)
      {
        test = start;
        continue;
      }
      let returns_existing_value = matches!(self.ins(start), Some((Op::Return, _, count, ..))
        if count == 1 || count > 1 && self.optimization == OptimizationLevel::Roundtrip);
      if jump != start + 1 || !returns_existing_value {
        return self
          .prepared_value_base(start, jump)
          .or_else(|| AnalyzeInitializerFrame { end: jump }.analyze((self, start)))
          .or_else(|| self.reassigned_guard_base(test, start, jump))
          .or_else(|| self.disjunction_value_base(test, start, jump))
          .or_else(|| self.arithmetic_local_before_join_binding(test, jump))
          .or_else(|| self.comparison_base_before_flag(test, start, jump))
          .or_else(|| self.comparison_base_before_choice(test, start, jump))
          .or_else(|| self.comparison_base_before_loop_break(test, start, jump))
          .or_else(|| self.call_base_before_join(test, start, jump))
          .or_else(|| self.comparison_base_after_update(test, start, jump))
          .or_else(|| self.comparison_base_after_reset(test, start, jump))
          .or_else(|| self.branch_base_after_writes(test, start, jump))
          .or_else(|| self.branch_base_after_nested_tests(test, start, jump))
          .or_else(|| self.branch_base_before_field_local(start, jump))
          .or_else(|| {
            (self.optimization == OptimizationLevel::Roundtrip)
              .then(|| self.literal_choice_base(test, start, jump))
              .flatten()
          });
      }

      // A direct return can use values already in registers. Look for the
      // first new allocation on the continuing path.
      match self.ins(jump)? {
        (Op::LoadNil, base, ..) => return Some(base),
        (Op::Eq | Op::Lt | Op::Le | Op::Test, ..)
          if self.optimization == OptimizationLevel::Roundtrip
            && matches!(self.ins(jump + 1), Some((Op::Jmp, ..))) =>
        {
          test = jump;
        }
        _ => {
          let end = self.f.code.len();
          return self
            .prepared_value_base(jump, end)
            .or_else(|| AnalyzeInitializerFrame { end }.analyze((self, jump)))
            .or_else(|| self.continuing_base_after_stores(test, jump))
            .or_else(|| self.field_local_before_call(jump));
        }
      }
    }
    None
  }

  fn branch_base_before_field_local(&self, start: usize, end: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    // A separate allocation above a field local reveals the slots
    // occupied when entering the arm.
    match self.ins(start)? {
      (Op::GetTable, base, receiver, key, _)
        if receiver < base && key >= 256 && start + 1 < end =>
      {
        (self.prepared_value_base(start + 1, end) == Some(base + 1)).then_some(base)
      }
      (Op::GetUpval | Op::GetGlobal, base, ..) if start + 2 < end => {
        (matches!(self.ins(start + 1), Some((Op::GetTable, dst, receiver, key, _))
          if dst == base && receiver == base && key >= 256)
          && matches!(self.ins(start + 2), Some((Op::NewTable, table, ..)) if table == base + 1))
        .then_some(base)
      }
      _ => None,
    }
  }

  fn field_local_before_call(&self, start: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (Op::GetUpval | Op::GetGlobal, base, ..) = self.ins(start)? else {
      return None;
    };
    // The continuing path loads a field before making a call prepared
    // above it. The field's slot identifies the active locals even when
    // the call reads a different local below the field.
    (matches!(self.ins(start + 1), Some((Op::GetTable, dst, receiver, key, _))
      if dst == base && receiver == base && key >= 256)
      && matches!(self.ins(start + 2), Some((Op::GetUpval | Op::GetGlobal, dst, ..)) if dst == base + 1)
      && matches!(self.ins(start + 3), Some((Op::Move, dst, arg, ..)) if dst == base + 2 && arg <= base)
      && matches!(self.ins(start + 4), Some((Op::Call, dst, 2, 2, _)) if dst == base + 1))
    .then_some(base)
  }

  pub(super) fn inline_guard_before_capture(
    &mut self,
    test: usize,
    start: usize,
    depth: usize,
    body: &mut Vec<Stmt>,
    condition: &mut Expr,
  ) -> Option<()> {
    if let Some((begin, _)) = self.released_comparison_setup(test) {
      if begin >= start && body.len() >= test - begin && !self.enters_span_after_start(begin, test)
      {
        let saved = self.attempt.checkpoint();
        if let Some((folded, written)) = self.inline_operand(begin, test, condition.clone(), depth)
        {
          if self.dead_on_edges(test, written) {
            *condition = folded;
            body.truncate(body.len() - (test - begin));
            return Some(());
          }
        }
        self.attempt.restore(saved);
      }
    }
    if self
      .inline_return_guard_pair(test, start, depth, body, condition)
      .is_some()
    {
      return Some(());
    }
    if self.released_comparison_operand(test).is_some() {
      let prior = test.checked_sub(1)?;
      if prior >= start && !body.is_empty() && !self.has_external_entry(prior, test + 1) {
        let saved = self.attempt.checkpoint();
        if let Some((value, written)) = self.inline_operand(prior, test, condition.clone(), depth) {
          if self.dead_on_edges(test, written) {
            *condition = value;
            body.pop();
            return Some(());
          }
        }
        self.attempt.restore(saved);
      }
    }
    let prev = test.checked_sub(1)?;
    let (op, result, input, count, _) = self.ins(prev)?;
    let first = test + 2;
    let jump = self.target(test + 1)?;
    let stores = AnalyzeStoreRun { end: jump }.analyze((self, first));
    let prepares_closure = self.optimization == OptimizationLevel::Roundtrip
      && op == Op::Call
      && count == 2
      && stores.reads & !Registers::below(result) == Registers::EMPTY
      && matches!(self.ins(stores.next), Some((Op::Closure, dst, ..)) if dst == result);
    let closure_store = self.optimization == OptimizationLevel::Roundtrip
      && op == Op::GetTable
      && self.graph.lift(first).is_ok_and(|closure| {
        matches!(closure.operation, Operation::Closure { target, .. } if target == result)
          && closure.end + 1 == jump
          && matches!(self.ins(closure.end), Some((Op::SetTable, table, key, value, _))
            if table == input && key == count && value == result)
      });
    let reuses_slot = match self.ins(first)? {
      (Op::Method, base, ..) => base == result,
      (Op::NewTable, base, ..) => op == Op::GetTable && base == result,
      (Op::GetTable, dst, receiver, ..) if op == Op::Call && dst == result && receiver < result => {
        matches!(self.ins(first + 1), Some((Op::Eq | Op::Lt | Op::Le, _, left, right, _)) if left == result || right == result)
          && matches!(self.ins(jump), Some((Op::GetUpval | Op::GetGlobal | Op::GetTable, into, ..)) if into == result)
      }
      (Op::GetUpval | Op::GetGlobal | Op::GetTable | Op::GetTabUp, dst, ..) if dst == result => {
        matches!(self.ins(first + 1), Some((Op::Method, base, receiver, ..))
          if base == result && receiver == result)
          || self.field_closure_finishes_frame(first, first + 1, jump, result)
      }
      _ => prepares_closure || closure_store,
    };
    if !self.all_captures.contains(result) || !condition.reads().contains(result) {
      return None;
    }
    // The guard's value can be dead while its binding is still live.
    // A closure opened inside the arm can observe a write after the join.
    if self.captured_at(jump).contains(result)
      && !matches!(self.ins(jump), Some((Op::Close, base, ..)) if base <= result)
    {
      return None;
    }
    // A field test can also give up its slot to a table receiver or a
    // call in the next arm. Reuse the same operand frame check as for
    // assignments, then prove the old value is dead on both edges.
    if !reuses_slot
      && !(op == Op::GetTable
        && self.optimization == OptimizationLevel::Roundtrip
        && self
          .assignment_reuse_base(first, jump, false)
          .or_else(|| self.prepared_value_base(first, jump))
          == Some(result))
    {
      return None;
    }
    let Some(Stmt::Set(to, values)) = body.last() else {
      return None;
    };
    let ([Expr::Reg(dst)], [value]) = (to.as_slice(), values.as_slice()) else {
      return None;
    };
    if *dst != result {
      return None;
    }
    // A grouped call already includes the operand statements. Removing
    // one statement per instruction here would erase unrelated writes
    // immediately preceding the call.
    let grouped =
      matches!(value, Expr::Method(..)) || to.range().is_some_and(|words| words.start < prev);
    let (begin, receiver, statements) = match (op, value) {
      (Op::GetTable, Expr::Field(..)) => (prev, Some(input), 1),
      (Op::Call, Expr::Call(..)) if !grouped && prepares_closure && input > 0 => {
        let begin = prev.checked_sub(input)?;
        let simple_setup = (begin..prev).enumerate().all(|(offset, pc)| {
          matches!(self.ins(pc), Some((Op::Move | Op::LoadK | Op::GetUpval | Op::GetGlobal | Op::GetTable, dst, ..)) if dst == result + offset)
            || matches!(self.ins(pc), Some((Op::LoadBool, dst, _, 0, _)) if dst == result + offset)
        });
        if !simple_setup {
          return None;
        }
        (begin, None, input + 1)
      }
      (Op::Call, Expr::Call(..) | Expr::Method(..)) if grouped => {
        if self.enters_span_after_start(prev, test) || !self.dead_on_edges(test, slot(result)) {
          return None;
        }
        let mut branch = Stmt::synthetic_return(vec![condition.clone()]);
        if !crate::simplify::substitute_with_cells(
          &mut branch,
          result,
          value,
          self.captured_at(test),
          self.attempt.possible_cells,
        ) {
          return None;
        }
        let Stmt::Return { mut values, .. } = branch else {
          unreachable!()
        };
        *condition = values.pop()?;
        body.pop();
        return Some(());
      }
      (Op::Call, Expr::Call(..)) if input == 2 && count == 2 => {
        let method = prev.checked_sub(1)?;
        let (Op::Method, base, object, ..) = self.ins(method)? else {
          return None;
        };
        if base != result {
          return None;
        }
        (method, Some(object), 3)
      }
      _ => return None,
    };
    let load = receiver == Some(result)
      && begin > start
      && matches!(self.ins(begin - 1), Some((Op::GetUpval | Op::GetGlobal | Op::GetTabUp, dst, ..)) if dst == result);
    let begin = begin - usize::from(load);
    let statements = statements + usize::from(load);
    if begin < start || body.len() < statements || self.enters_span_after_start(begin, test) {
      return None;
    }
    // The guard's value is dead on both exits. A later closure can bind
    // that slot to a new local, independently of the guard's temporary.
    let (expression, written) = self.inline_operand(begin, test, condition.clone(), depth)?;
    let overwritten_at_recursive_join = closure_store
      && written == slot(result)
      && !self.captured_at(test).contains(result)
      && !self.live_at(first).contains(result)
      && matches!(self.ins(jump), Some((Op::Closure, target, ..)) if target == result)
      // A self-capture refers to the closure written into the slot.
      && self.graph.captures_in(jump..jump + 1).contains(result);
    if !overwritten_at_recursive_join && !self.dead_on_edges(test, written) {
      return None;
    }
    *condition = expression;
    body.truncate(body.len() - statements);
    Some(())
  }

  fn inline_return_guard_pair(
    &mut self,
    test: usize,
    start: usize,
    depth: usize,
    body: &mut Vec<Stmt>,
    condition: &mut Expr,
  ) -> Option<()> {
    if self.optimization != OptimizationLevel::Roundtrip
      || !matches!(self.ins(test + 2), Some((Op::Return, _, 1, ..)))
    {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let base = left.min(right);
    let begin = test.checked_sub(4)?;
    if left.max(right) != base + 1
      || !self.all_captures.contains(base + 1)
      || begin < start
      || body.len() < 4
      || self.has_external_entry(begin, test + 1)
      || !(0..2).all(|offset| {
        let slot = base + offset;
        let pc = begin + offset * 2;
        matches!(self.ins(pc), Some((Op::GetUpval | Op::GetGlobal, into, ..)) if into == slot)
          && matches!(self.ins(pc + 1), Some((Op::GetTable, into, table, key, _))
            if into == slot && table == slot && key >= 256)
      })
    {
      return None;
    }
    let saved = self.attempt.checkpoint();
    let folded = self.inline_operand(begin, test, condition.clone(), depth);
    let Some((expression, _)) = folded.filter(|(_, written)| self.dead_on_edges(test, *written))
    else {
      self.attempt.restore(saved);
      return None;
    };
    *condition = expression;
    body.truncate(body.len() - 4);
    Some(())
  }

  pub(super) fn literal_choice_base(
    &self,
    test: usize,
    start: usize,
    jump: usize,
  ) -> Option<usize> {
    let (op, tested, left, right, _) = self.ins(test)?;
    // The test can jump to either boolean load. The selected expression
    // skips both loads to reach the consumer of their common result slot.
    let fallback = match self.ins(jump)? {
      (Op::LoadBool, _, 1, 0, _) => jump.checked_sub(1)?,
      _ => jump,
    };
    if start >= fallback || self.ins(fallback - 1)?.0 != Op::Jmp {
      return None;
    }
    let join = self.target(fallback - 1)?;
    let result = match self.ins(join)? {
      (Op::Return, result, 2, _, _) if op.is_comparison() && left.min(right) < result => result,
      // A short-circuit field write can test existing operands below its value slots.
      (Op::SetTable, table, key, result, _)
        if table < result
          && (key < result || key >= 256)
          && (op == Op::Test && tested < result
            || op.is_comparison()
              && (left < result || left >= 256)
              && (right < result || right >= 256)) =>
      {
        result
      }
      _ => return None,
    };
    // Selecting between two constants tests the first in the same
    // slot that supplies the final store.
    if join == fallback + 1
      && fallback == start + 3
      && matches!(self.ins(start), Some((Op::LoadK, slot, ..)) if slot == result)
      && matches!(self.ins(start + 1), Some((Op::Test, slot, _, 1, _)) if slot == result)
      && matches!(self.ins(fallback), Some((Op::LoadK, slot, ..)) if slot == result)
    {
      return Some(result);
    }
    (join == fallback + 2
      && matches!(self.ins(fallback), Some((Op::LoadBool, dest, 0, 1, _)) if dest == result)
      && matches!(self.ins(fallback + 1), Some((Op::LoadBool, dest, 1, 0, _)) if dest == result)
      && (start..fallback - 1).all(|pc| self.graph.value_destination(pc).is_some()))
    .then_some(result)
  }

  fn reassigned_guard_base(&self, test: usize, start: usize, join: usize) -> Option<usize> {
    let (Op::Test, tested, ..) = self.ins(test)? else {
      return None;
    };
    let (Op::Call, result, _, 2, _) = self.ins(test.checked_sub(1)?)? else {
      return None;
    };
    if result != tested {
      return None;
    }
    let nested_test = self.next_guard_test(start, join)?;
    let then_start = nested_test + 2;
    let else_start = self.target(nested_test + 1)?;
    if else_start <= then_start || else_start >= join {
      return None;
    }
    let then_end = else_start - 1;
    if !matches!(self.ins(then_end), Some((Op::Jmp, ..))) || self.target(then_end)? != join {
      return None;
    }
    let base = tested + 1;
    let reassigns = |first, end| {
      self.prepared_value_base(first, end) == Some(base)
        && (first + 1..end.min(first + 24)).any(|pc| {
          matches!((self.ins(pc - 1), self.ins(pc)),
            (Some((Op::Call, call, _, 2, _)), Some((Op::Move, to, from, ..)))
              if to == tested && from == call && call >= base)
        })
    };
    // Both nested arms assign later call results into the tested local.
    (reassigns(then_start, then_end) && reassigns(else_start, join)).then_some(base)
  }

  fn disjunction_value_base(&self, test: usize, next_test: usize, arm: usize) -> Option<usize> {
    let (left, right) = self.comparison_operands(test)?;
    let (Op::Call, result, _, 2, _) = self.ins(test.checked_sub(1)?)? else {
      return None;
    };
    let (Op::Test, other, ..) = self.ins(next_test)? else {
      return None;
    };
    if (result != left && result != right)
      || other >= result
      || arm != next_test + 2
      || !matches!(self.ins(next_test + 1), Some((Op::Jmp, ..)))
    {
      return None;
    }
    // Both true edges enter the same arm. Its first expression uses the
    // free slots after the tests, even when the second test has no setup.
    self
      .prepared_value_base(arm, self.target(next_test + 1)?)
      .filter(|&base| base > result)
  }

  fn call_base_before_join(&self, test: usize, start: usize, join: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip || join != start + 1 {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let (Op::Call, result, _, 2, _) = self.ins(test.checked_sub(2)?)? else {
      return None;
    };
    let (Op::GetTable, field, source, key, _) = self.ins(test - 1)? else {
      return None;
    };
    if field != result + 1
      || source >= result
      || key < 256
      || !((left == result && right == field) || (left == field && right == result))
      || !matches!(self.ins(start), Some((Op::LoadK, into, ..)) if into < result)
    {
      return None;
    }
    // The clamp only updates an older binding. The next setup's first
    // slot shows whether the call result stayed below the comparison.
    let end = self.f.code.len();
    self
      .prepared_value_base(join, end)
      .or_else(|| {
        let next_test = self.next_guard_test(join, end)?;
        (matches!(self.ins(join), Some((Op::GetTable, into, ..)) if into == field)
          && self.graph.at(next_test)?.flow.reads.contains(field))
        .then_some(field)
      })
      .filter(|&base| base == field)
  }

  fn comparison_base_after_update(&self, test: usize, start: usize, end: usize) -> Option<usize> {
    let (left, right) = self.comparison_operands(test)?;
    let (Op::GetTable, tested, table, key, _) = self.ins(test.checked_sub(1)?)? else {
      return None;
    };
    if table >= tested || key < 256 {
      return None;
    }
    let other = match (left == tested, right == tested) {
      (true, false) => right,
      (false, true) => left,
      _ => return None,
    };
    let (op, dest, source, value, _) = self.ins(start)?;
    if dest >= tested {
      return None;
    }
    if op == Op::Move
      && source < tested
      && other < tested
      && self.optimization == OptimizationLevel::Roundtrip
    {
      // A copy between lower locals leaves the tested field's slot occupied
      // if the next expression starts immediately above it.
      return self
        .prepared_value_base(start + 1, end)
        .filter(|&base| base == tested + 1);
    }
    if other < 256 {
      return None;
    }
    // Updating an older local uses no new slot. Look for the first prepared
    // expression, following the else edge if the update ends the first arm.
    let base = match op {
      _ if self.graph.arithmetic(start).is_some() && source == dest && value >= 256 => {
        self.prepared_value_base(start + 1, end)
      }
      Op::LoadK | Op::LoadBool
        if self.optimization == OptimizationLevel::Roundtrip
          && (op == Op::LoadK || value == 0)
          && start + 2 == end
          && self.ins(start + 1)?.0 == Op::Jmp =>
      {
        let join = self.target(start + 1)?;
        if end >= join {
          return None;
        }
        self
          .prepared_value_base(end, join)
          .or_else(|| self.branch_base_before_field_local(end, join))
      }
      _ => None,
    };
    base.filter(|&base| base == tested + 1)
  }

  fn comparison_base_before_choice(&self, test: usize, start: usize, end: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip || start + 3 >= end {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let choice = self.test_set_for_lift(start)?;
    let base = choice.copy.destination;
    if left.max(right) != base || left.min(right) + 1 != base || choice.copy.source >= base {
      return None;
    }
    // The choice reuses the comparison's upper operand. Its following
    // expression starts above that result, leaving the lower operand local.
    let join = start + 3;
    (choice.jump_on_truthy() == Some(true)
      && self.target(start + 1) == Some(join)
      && matches!(self.ins(start + 2), Some((Op::LoadK, dst, ..)) if dst == base)
      && self.prepared_value_base(join, end) == Some(base + 1))
    .then_some(base)
  }

  fn arithmetic_local_before_join_binding(&self, test: usize, join: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip || join <= test + 2 {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let (result, ..) = self.graph.arithmetic(test.checked_sub(1)?)?;
    if left != result && right != result {
      return None;
    }
    let (Op::LoadK, base, ..) = self.ins(join)? else {
      return None;
    };
    let (left, right) = self.comparison_operands(join + 1)?;
    // The join starts a new initializer. The next guard only reads
    // older operands and its first frame starts above that initializer.
    let lower = |operand| operand < base || operand >= 256;
    let arm_end = self.plain_jump_target(join + 2)?;
    (base == result + 1
      && lower(left)
      && lower(right)
      && self.prepared_value_base(join + 3, arm_end) == Some(base + 1))
    .then_some(base)
  }

  fn comparison_base_before_flag(&self, test: usize, start: usize, end: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let (Op::LoadBool, flag, initial @ (0 | 1), 0, _) = self.ins(start)? else {
      return None;
    };
    if flag != left.max(right) + 1 {
      return None;
    }
    let lower = |operand| operand < flag || operand >= 256;
    let tests = start + 1;
    let update = (tests..end.min(tests + 16)).step_by(2).find(|&pc| {
      !matches!(self.ins(pc), Some((Op::Eq | Op::Lt | Op::Le, _, left, right, _)) if lower(left) && lower(right))
    })?;
    // The inner comparisons either change the flag or skip its update.
    // The later test and allocation confirm the flag's original slot.
    (update > tests
      && matches!(self.ins(update), Some((Op::LoadBool, dst, value, 0, _)) if dst == flag && value == 1 - initial)
      && matches!(self.ins(update + 1), Some((Op::Test, tested, ..)) if tested == flag)
      && self.plain_jump_target(update + 2) == Some(end)
      && (tests..update).step_by(2).all(|pc| {
        matches!(self.plain_jump_target(pc + 1), Some(target) if target == update || target == update + 1)
      })
      && self.prepared_value_base(update + 3, end) == Some(flag + 1))
    .then_some(flag)
  }

  fn comparison_base_before_loop_break(
    &self,
    test: usize,
    start: usize,
    join: usize,
  ) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip || start + 1 != join {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let tested = left.max(right);
    if !matches!(self.ins(test.checked_sub(1)?), Some((Op::LoadK, slot, ..)) if slot == tested)
      || !matches!(self.ins(test.checked_sub(3)?), Some((Op::Test, slot, ..)) if slot == tested)
      || self.plain_jump_target(test - 2) != Some(test)
    {
      return None;
    }
    let exit = self.plain_jump_target(start)?;
    let latch = exit.checked_sub(1)?;
    if join >= latch || !matches!(self.ins(latch), Some((Op::ForLoop, ..))) {
      return None;
    }
    let (Op::SetTable, receiver, key, value, _) = self.ins(join)? else {
      return None;
    };
    let lower = |operand| operand < tested || operand >= 256;
    // The continuing edge stores only existing operands. Its next field
    // lookup starts above the fallback local used by the comparison.
    (receiver < tested
      && lower(key)
      && lower(value)
      && self.prepared_value_base(join + 1, latch) == Some(tested + 1))
    .then_some(tested + 1)
  }

  fn branch_base_after_writes(&self, test: usize, start: usize, end: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (Op::Test, tested, ..) = self.ins(test)? else {
      return None;
    };
    let (Op::Call, result, _, 2, _) = self.ins(test.checked_sub(1)?)? else {
      return None;
    };
    if result != tested {
      return None;
    }

    // A direct write below the call result can update an older local before
    // the branch needs expressions again. Look for their allocation base.
    let next = (start..end.min(start + 8)).find(|&pc| match self.ins(pc) {
      Some((Op::LoadK, dest, ..) | (Op::LoadBool, dest, _, 0, _) | (Op::LoadNil, _, dest, ..)) => {
        dest >= tested
      }
      _ => true,
    })?;
    if next == start {
      return None;
    }
    self
      .prepared_value_base(next, end)
      .filter(|&base| base > tested)
  }

  fn continuing_base_after_stores(&self, test: usize, start: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (Op::Call, tested, _, 2, _) = self.ins(test.checked_sub(1)?)? else {
      return None;
    };
    let uses_result = match self.ins(test)? {
      (Op::Test, input, ..) => input == tested,
      (Op::Eq | Op::Lt | Op::Le, _, left, right, _) => left == tested || right == tested,
      _ => false,
    };
    if !uses_result {
      return None;
    }

    // These writes use existing values. The first new allocation can show
    // that the successful guard keeps its result in a local.
    let ready = |operand| operand < tested || operand >= 256;
    let end = self.f.code.len();
    let next = (start..end.min(start + 8)).find(|&pc| match self.ins(pc) {
      Some((Op::SetGlobal | Op::SetUpval, source, ..)) => source >= tested,
      Some((Op::SetTable, table, key, value, _)) => table >= tested || !ready(key) || !ready(value),
      _ => true,
    })?;
    if next == start {
      return None;
    }
    self
      .prepared_value_base(next, end)
      .filter(|&base| base == tested + 1)
  }

  fn comparison_base_after_reset(&self, test: usize, start: usize, join: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip || join != start + 1 {
      return None;
    }
    let (left, right) = self.comparison_operands(test)?;
    let (op, tested, _, skip, _) = self.ins(start)?;
    if !(op == Op::LoadK || op == Op::LoadBool && skip == 0)
      || !((left == tested && right >= 256) || (right == tested && left >= 256))
      || !matches!(self.ins(test.checked_sub(1)?), Some((Op::GetTable, slot, ..) | (Op::Call, slot, _, 2, _)) if slot == tested)
    {
      return None;
    }
    // A clamp can overwrite the tested local. The first statement after
    // the join still allocates its operands above that local.
    self
      .prepared_value_base(join, self.f.code.len())
      .filter(|&base| base == tested + 1)
  }

  fn branch_base_after_nested_tests(
    &self,
    test: usize,
    mut start: usize,
    mut end: usize,
  ) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let result = match self.ins(test.checked_sub(1)?)? {
      (Op::Call, result, _, 2, _) | (Op::GetUpval | Op::GetGlobal | Op::GetTable, result, ..) => {
        result
      }
      (Op::LoadK, result, ..)
        if self.field_choice_ends_before(test, result)
          || self.plain_jump_target(test.checked_sub(2)?) == Some(test) =>
      {
        result
      }
      _ => return None,
    };
    let tests_result = match self.ins(test)? {
      (Op::Test, tested, ..) => tested == result,
      (Op::Eq | Op::Lt | Op::Le, _, left, right, _) => left == result || right == result,
      _ => false,
    };
    if !tests_result {
      return None;
    }
    // These tests need no setup and leave the guard result untouched.
    let lower_operand = |operand| operand < result || operand >= 256;
    let direct_test = |pc| {
      self.ins(pc + 1).is_some_and(|(op, ..)| op == Op::Jmp)
        && match self.ins(pc) {
          Some((Op::Test, input, ..)) => input < result,
          Some((Op::Eq | Op::Lt | Op::Le, _, left, right, _)) => {
            lower_operand(left) && lower_operand(right)
          }
          _ => false,
        }
    };
    for _ in 0..8 {
      // Updating an existing local in place leaves the first available
      // operand slot unchanged, even between direct tests.
      if self.graph.arithmetic(start).is_some()
        && matches!(self.ins(start), Some((_, dst, source, rhs, _))
          if dst == source && dst < result && lower_operand(rhs))
      {
        start = self.graph.at(start)?.end;
        if start >= end {
          return None;
        }
        if let Some(base) = self.prepared_value_base(start, end) {
          return (base == result + 1).then_some(base);
        }
        continue;
      }
      if !direct_test(start) {
        return None;
      }
      let jump = self.target(start + 1)?;
      start += 2;
      if jump <= start {
        return None;
      }
      // A true edge can skip other direct tests to enter the same arm.
      // All paths to that arm start above the original guard local.
      if jump < end
        && jump - start <= 16
        && (jump - start) % 2 == 0
        && (start..jump).step_by(2).all(|pc| {
          direct_test(pc)
            && matches!(self.target(pc + 1), Some(target) if target == jump || target == end)
        })
        && self.prepared_value_base(jump, end) == Some(result + 1)
      {
        return Some(result + 1);
      }
      if jump > end {
        // The inner false edge can skip an outer else arm. Only use
        // allocations before the outer then arm's jump to that join.
        let exit = end.checked_sub(1)?;
        if self.ins(exit)?.0 != Op::Jmp || self.target(exit)? != jump || exit <= start {
          return None;
        }
        end = exit;
      } else {
        end = jump;
      }
      if let Some(base) = self.prepared_value_base(start, end) {
        return (base == result + 1).then_some(base);
      }
    }
    None
  }

  fn field_choice_ends_before(&self, test: usize, result: usize) -> bool {
    let Some(start) = test.checked_sub(6) else {
      return false;
    };
    // A lower local and its field can both skip to a default load.
    // The comparison reads the same result slot on either path.
    matches!((self.ins(start), self.ins(start + 2), self.ins(start + 3)),
      (Some((Op::Test, source, _, 0, _)), Some((Op::GetTable, field, receiver, ..)), Some((Op::Test, held, _, 1, _)))
        if source < result && source == receiver && field == result && held == result)
      && self.plain_jump_target(start + 1) == Some(test - 1)
      && self.plain_jump_target(start + 4) == Some(test)
  }

  pub(super) fn prepared_value_base(&self, start: usize, end: usize) -> Option<usize> {
    self.prepared_base(start, end, false)
  }

  pub(super) fn prepared_assignment_base(&self, start: usize, end: usize) -> Option<usize> {
    self.prepared_base(start, end, true)
  }

  fn prepared_base(&self, start: usize, end: usize, staged_stores: bool) -> Option<usize> {
    // A key beyond the RK range can be loaded into the register
    // where the lookup will put its result. Treat the pair as one
    // field access when locating the start of an operand frame.
    let step = self.graph.at(start)?;
    let start = match step.operation {
      Operation::Load {
        destination,
        value: RegisterValue::Constant(index),
      } if index >= 256
        && step.end < end
        && matches!(self.ins(step.end), Some((Op::GetTable | Op::GetTabUp, dst, _, key, _))
            if dst == destination && key == destination)
        && !self.has_external_entry(start, step.end + 1) =>
      {
        step.end
      }
      _ => start,
    };
    let (first, base, last, ..) = self.ins(start)?;
    self.graph.value_destination(start)?;
    if let Some(table) = self.indexed_store_base(start, end) {
      return Some(table);
    }
    let roundtrip = self.optimization == OptimizationLevel::Roundtrip;
    // In a,b = x,y Lua can write y directly into b before copying
    // the staged result of x into a. Both expressions use only older
    // bindings, and no path can reuse the staged value after the copy.
    if roundtrip
      && staged_stores
      && start + 2 < end
      && (matches!(first, Op::LoadK | Op::LoadBool | Op::Move) || first.is_operator())
      && matches!((self.ins(start+1), self.ins(start+2)),
        (Some((op, right, ..)), Some((Op::Move, left, source, ..)))
        if (op == Op::Move || op.is_operator())
          && source == base && left != right && left < base && right < base)
      && (self.graph.at(start)?.flow.reads | self.graph.at(start + 1)?.flow.reads)
        & !Registers::below(base)
        == Registers::EMPTY
      && !self.has_external_entry(start, start + 3)
      && !self.live_at(start + 3).contains(base)
    {
      return Some(base);
    }
    let computes_value = first.is_operator() && !self.graph.at(start)?.flow.reads.contains(base);
    let mut constructor_slots = Registers::EMPTY;
    let mut prepared = if staged_stores && first == Op::LoadNil {
      range(base, last + 1)
    } else {
      Registers::EMPTY
    };
    let mut next_instruction = start + 1;
    for pc in start + 1..end.min(start + 32) {
      if pc < next_instruction {
        continue;
      }
      let (op, dest, count, other, _) = self.ins(pc)?;
      let call = matches!(
        first,
        Op::Move | Op::GetUpval | Op::GetGlobal | Op::GetTable | Op::Method | Op::GetTabUp
      ) && matches!(op, Op::Call | Op::TailCall);
      let computed_return = op == Op::Return && count != 1;
      let store = matches!(op, Op::SetGlobal | Op::SetUpval | Op::SetTable);
      // A comparison or indexed store can use two operands prepared after
      // the guard. Its first temporary still shows where the free slots start.
      let ready = |operand| operand < base || operand >= 256 || prepared.contains(operand);
      let uses_base = (count == base && ready(other)) || (other == base && ready(count));
      let nested_comparison = roundtrip && op.is_comparison() && uses_base;
      // A value loaded for a test, or arithmetic prepared for a comparison,
      // can start above the local used by an earlier guard.
      let loaded_value = matches!(first, Op::GetGlobal | Op::GetTable | Op::GetTabUp)
        || roundtrip && first == Op::GetUpval;
      let tested = (loaded_value && op == Op::Test && dest == base
        || nested_comparison && (loaded_value || computes_value))
        && matches!(self.ins(pc + 1), Some((Op::Jmp, ..)));
      let indexed_store = roundtrip && op == Op::SetTable && dest < base && uses_base;
      // TESTSET can pass the prepared operand directly to a lower local.
      let copied_choice = roundtrip
        && matches!(
          first,
          Op::Move | Op::GetUpval | Op::GetGlobal | Op::GetTable | Op::GetTabUp
        )
        && op == Op::TestSet
        && count == base
        && dest < base
        && self.test_set_for_lift(pc).is_some()
        && self.dead_on_edges(pc, slot(base));
      if tested
        || indexed_store
        || copied_choice
        || dest == base && (call || computed_return || store)
      {
        return Some(base);
      }
      if staged_stores
        && (op == Op::SetTable && dest < base && ready(count) && ready(other)
          || matches!(op, Op::SetGlobal | Op::SetUpval) && prepared.contains(dest))
      {
        // A parallel assignment may write another result first.
        // Its last store still consumes the value at the start of the frame.
        continue;
      }
      if roundtrip && op == Op::Call && self.parallel_field_stores_use_base(pc, end, base, prepared)
      {
        return Some(base);
      }
      if roundtrip
        && op == Op::Closure
        && dest > base
        && self.graph.captures_in(pc..pc + 1).contains(base)
      {
        // The prefix reserved a local below the closure's temporary slot.
        return Some(base);
      }
      if roundtrip && op == Op::Closure && self.field_closure_finishes_frame(start, pc, end, base) {
        return Some(base);
      }
      // Stores into fresh table arguments are still part of the setup.
      if constructor_slots.contains(dest)
        && (op == Op::SetTable || op == Op::SetList && count != 0 && other != 0)
      {
        continue;
      }
      if roundtrip && op == Op::Closure && constructor_slots != Registers::EMPTY {
        let closure = self.graph.lift(pc).ok()?;
        let field = self.graph.lift(closure.end).ok()?;
        if matches!(field.operation, Operation::Store(Store::Field {
          table, value: Operand::Register(value), ..
        }) if constructor_slots.contains(table) && table < dest && value == dest)
        {
          // The closure and its capture descriptors produce a field value
          // within the same constructor argument frame.
          next_instruction = field.end;
          continue;
        }
      }
      // An operand can skip its default load when its current value or
      // a copied lower local is truthy. Both paths keep the frame base.
      let defaults_operand = op == Op::Test && prepared.contains(dest)
        || op == Op::TestSet && count < base && self.test_set_for_lift(pc).is_some();
      if roundtrip
        && defaults_operand
        && other == 1
        && dest > base
        && pc + 2 < end
        && matches!(self.ins(pc + 1), Some((Op::Jmp, ..)))
        && self.target(pc + 1) == Some(pc + 3)
        && matches!(self.ins(pc + 2),
          Some((Op::LoadK | Op::GetUpval | Op::GetGlobal, fallback, ..) | (Op::LoadBool, fallback, _, 0, _)) if fallback == dest)
      {
        next_instruction = pc + 2;
        continue;
      }
      if self
        .graph
        .value_destination(pc)
        .is_none_or(|slot| slot < base)
      {
        break;
      }
      if (op != Op::Call || other == 2) && (op != Op::Vararg || count == 2) {
        prepared |= if staged_stores && op == Op::LoadNil {
          range(dest, count + 1)
        } else {
          slot(dest)
        };
      }
      // A lower destination can reuse the temporaries above it.
      constructor_slots &= Registers::below(dest);
      if op == Op::NewTable && dest > base {
        constructor_slots |= slot(dest);
      }
    }
    None
  }

  fn field_closure_finishes_frame(&self, start: usize, pc: usize, end: usize, base: usize) -> bool {
    let Ok(closure) = self.graph.lift(pc) else {
      return false;
    };
    let Operation::Closure { target, .. } = closure.operation else {
      return false;
    };
    if target != base + 1 || closure.end >= end {
      return false;
    }
    let Ok(store) = self.graph.lift(closure.end) else {
      return false;
    };
    let Operation::Store(Store::Field {
      table,
      key,
      value: Operand::Register(value),
    }) = store.operation
    else {
      return false;
    };
    // The key (or receiver) and then the closure occupy an ordered
    // two-slot frame. Capture descriptors belong to the closure itself.
    let staged = if table == base {
      matches!(key, Operand::Constant(_)) || matches!(key, Operand::Register(slot) if slot < base)
    } else {
      table < base && key == Operand::Register(base)
    };
    let scratch = !Registers::below(base);
    value == target
      && staged
      && (self.live_at(start) | self.live_at(store.end) | self.graph.captures_in(pc..pc + 1))
        & scratch
        == Registers::EMPTY
      && !self.has_external_entry(start, store.end)
  }

  fn parallel_field_stores_use_base(
    &self,
    call: usize,
    end: usize,
    base: usize,
    prepared: Registers,
  ) -> bool {
    let Some((Op::Call, result, _, count @ 3.., _)) = self.ins(call) else {
      return false;
    };
    let last_store = call + count - 1;
    // Lua assigns expanded call results from right to left. The last
    // store uses the receiver prepared in the first available slot.
    result > base
      && last_store < end
      && matches!(self.ins(last_store), Some((Op::SetTable, dst, _, _, _)) if dst == base)
      && (call + 1..=last_store).all(|pc| {
        matches!(self.ins(pc), Some((Op::SetTable, dst, key, value, _))
          if dst < result && (dst == base || prepared.contains(dst))
            && key >= 256 && value == result + last_store - pc)
      })
  }

  pub(super) fn predicate_with_base(&self, pc: usize, branch_base: usize) -> Option<Expr> {
    let instruction = self.graph.lift(pc).ok()?;
    // TESTSET already accounts for the short-circuit copy.
    let assigned = (self.optimization == OptimizationLevel::Roundtrip
      && matches!(instruction.operation, Operation::Test(_)))
    .then(|| AnalyzeTestedAssignment.analyze((self, pc)))
    .flatten();
    let register = |register| {
      if Some(register) == assigned
        || (usize::from(self.f.signature.parameters)..branch_base).contains(&register)
      {
        Expr::RetainedLocal(register)
      } else {
        Expr::Reg(register)
      }
    };
    let expression = |operand| match operand {
      Operand::Register(source) => register(source),
      Operand::Constant(index) => Expr::K(index),
    };
    let (predicate, inverted) = match instruction.operation {
      Operation::Test(Test::Compare {
        operator,
        left,
        right,
        sense,
      }) => {
        if !instruction.has_structured_operands(self.f.signature, self.f.constants.len()) {
          return None;
        }
        // At the comparison both operands are already values. Testing the
        // lower slot first often matches the compiler's preparation order.
        // In "0 < t[2]", the comparison literal can be interned before
        // the field key even though GETTABLE executes first.
        let literal_first = matches!((left, right), (Operand::Constant(k), Operand::Register(r))
          if pc > 0 && self.first_constant_references().get(k) == Some(&pc)
            && matches!(self.ins(pc - 1), Some((Op::GetTable, dst, _, key, _))
              if dst == r && key > 256 + k
                && self.first_constant_references().get(key - 256) == Some(&(pc - 1))));
        let (operator, left, right) = match operator {
          // EQK always places its constant on the right. When the
          // literal was interned before a key used to evaluate the other
          // operand, it must be written on the left to keep that order.
          Comparison::Equal
            if !self.f.compiler.dual_rk
              && matches!(right, Operand::Constant(k)
              if self.first_constant_references().get(k) == Some(&pc)
                && self.first_constant_references().get(k + 1).is_some_and(|&at| at < pc)
                && !matches!(self.f.constants[k],Constant::Number(_) | Constant::Integer(_))
                // Two literal operands are ordered when rendering,
                // after the preceding load has been substituted.
                && !(pc > 0 && matches!((left,self.ins(pc-1)),
                  (Operand::Register(r),Some((Op::LoadK|Op::LoadBool|Op::LoadNil,dst,..))) if r==dst))) =>
          {
            ("==", right, left)
          }
          Comparison::Less if !literal_first && left.encoded() > right.encoded() => {
            (">", right, left)
          }
          Comparison::LessEqual if !literal_first && left.encoded() > right.encoded() => {
            (">=", right, left)
          }
          _ => (operator.symbol(), left, right),
        };
        (
          binary(operator, expression(left), expression(right)),
          sense != 0,
        )
      }
      Operation::TestSet(_) => {
        let test = self.test_set_for_lift(pc)?;
        if test.copy.source >= usize::from(self.f.signature.stack) {
          return None;
        }
        let Some(truthy) = test.jump_on_truthy() else {
          return Some(Expr::Bool(false));
        };
        (register(test.copy.source), truthy)
      }
      Operation::Test(Test::Truth {
        register: source,
        jump_on_truthy,
      }) => {
        if !instruction.has_structured_operands(self.f.signature, self.f.constants.len()) {
          return None;
        }
        if self.tested_nil_slot(pc) == Some(source) {
          let value = if pc == 0 { Expr::Nil } else { register(source) };
          // A bare nil can compile to JMP or a false literal. Keep the
          // TEST in exact output even though the result is known.
          return Some(if self.retained_tests.is_none() {
            binary("and", value, Expr::Bool(true))
          } else {
            value
          });
        }
        let value = if self.retains_truth_operand(pc, source, jump_on_truthy)
          || self.fallback_copies_into_stored_choice(pc, source)
          || self.tests_local_update(pc, source, jump_on_truthy)
        {
          Expr::RetainedLocal(source)
        } else {
          register(source)
        };
        (value, jump_on_truthy)
      }
      _ => return None,
    };
    Some(if inverted {
      negate(predicate)
    } else {
      predicate
    })
  }

  fn fallback_copies_into_stored_choice(&self, test: usize, register: usize) -> bool {
    let Some(fallback) = self.test_set_for_lift(test + 3) else {
      return false;
    };
    // The fallback prepares its value above the tested local, then
    // copies it into that local on one edge to the common join.
    fallback.copy.destination == register
      && fallback.copy.source > register
      && self.target(test + 4) == self.target(test + 1)
      && self.graph.value_destination(test + 2) == Some(fallback.copy.source)
      && self.test_reads_stored_choice(test, register)
  }

  fn tests_local_update(&self, pc: usize, register: usize, truthy: bool) -> bool {
    if self.optimization != OptimizationLevel::Roundtrip
      || pc == 0
      || self.plain_jump_target(pc + 1) != Some(pc + 3)
      || !matches!(self.graph.lift(pc + 2).map(|ins| ins.operation),
        Ok(Operation::Load { destination, .. }) if destination == register)
    {
      return false;
    }

    // A key above the destination, or a preceding result copied down
    // across it, can identify a field written into an existing local.
    // Inlining the field would introduce a TESTSET from a higher slot.
    if let Some((Op::GetTable, dst, table, key, _)) = self.ins(pc - 1) {
      let high_key = key < 256 && key > register;
      let copied_result = pc.checked_sub(2).is_some_and(|prior| {
        matches!(self.ins(prior), Some((Op::Move, dst, source, ..))
          if dst < register && source == register + 1)
      });
      if dst == register && table < register && (high_key || copied_result) {
        return true;
      }
    }

    // The previous short-circuit expression joins at this test.
    // Preserve the assignment between the two jumps.
    pc.checked_sub(3).is_some_and(|earlier| {
      matches!(self.ins(earlier), Some((Op::Test, first, _, sense, _))
        if first == register && sense == usize::from(truthy))
        && self.plain_jump_target(earlier + 1) == Some(pc)
        && self.graph.value_destination(pc - 1) == Some(register)
        && !self.has_external_entry(earlier, pc + 1)
    })
  }

  fn retains_truth_operand(&self, pc: usize, register: usize, jump_on_truthy: bool) -> bool {
    // Keep copies used by terminal guards and literals whose truth
    // would otherwise be folded before the observed TEST.
    self.optimization == OptimizationLevel::Roundtrip
      && pc.checked_sub(1).is_some_and(|prev| {
        match self.ins(prev) {
          Some((Op::Move, dst, src, ..)) if dst == register && src < dst => {
            // The guard's operand is a copy held in its own local.
            self.ins(pc + 1).is_some_and(|i| i.0 == Op::Jmp)
              && self.ins(pc + 2).is_some_and(|i| i.0 == Op::Return)
          }
          Some((Op::LoadK, dst, _, _, k)) if !jump_on_truthy => {
            dst == register
              && self
                .f
                .constants
                .get(k)
                .is_some_and(Constant::is_truthy_literal)
          }
          Some((Op::LoadBool, dst, 1, 0, _)) if !jump_on_truthy && dst == register => {
            let materialized = matches!(prev.checked_sub(1).and_then(|i| self.ins(i)),
              Some((Op::LoadBool, other, 0, 1, _)) if other == register);
            // If the test continues a compound guard, its
            // materialized value can still be a temporary.
            !materialized || !self.continues_guard(pc)
          }
          _ => false,
        }
      })
  }

  // A predicate jumps over its fallthrough arm when it is false. Adjacent
  // groups with a common exit form a short-circuit expression. Reducing a
  // group keeps the two exits of its rightmost test, so an earlier jump can
  // skip an entire parenthesized operand.
  pub(super) fn compound_guard(
    &mut self,
    first: usize,
    end: usize,
    depth: usize,
    local_target: impl Fn(usize) -> usize,
    loop_exit: Option<usize>,
  ) -> Option<(usize, Condition)> {
    // Tests inside a loop arm can share the enclosing loop's exit even
    // when the arm ends at an iterator or an alternate branch.
    let last_target = loop_exit.unwrap_or(end).max(end);
    let local_target = |target| {
      let target = local_target(target);
      if target <= end || Some(target) == loop_exit {
        target
      } else {
        usize::MAX
      }
    };
    let condition = self.branch_predicate(first)?;
    let next = self.target(first + 1)?;
    // An earlier disjunct can jump through the final goto to a
    // backward label. The last test jumps over the goto itself.
    if next <= first
      && self.has_label(next)
      && matches!(
        self.f.compiler.gotos,
        GotoMode::SeparateJump | GotoMode::ReservedClose
      )
    {
      let mut start = first + 2;
      for _ in 1..MAX_GUARD_TERMS {
        let Some(test) = self.next_guard_test(start, end) else {
          break;
        };
        let jump = test + 2;
        if jump >= end {
          break;
        }
        if self.plain_jump_target(test + 1) == Some(jump + 1)
          && self.plain_jump_target(jump) == Some(next)
        {
          if let Some(guard) =
            self.guard_before_jump(first, jump + 1, jump, next, depth, &condition)
          {
            return Some(guard);
          }
        }
        start = jump;
      }
    }
    if next > first + 4 && next < end {
      let jump = next - 1;
      if let Some(exit) = self
        .plain_jump_target(jump)
        .filter(|&pc| next < pc && pc <= end)
      {
        if let Some(guard) = self.guard_before_jump(first, next, jump, exit, depth, &condition) {
          return Some(guard);
        }
      }
    }
    self.join_guard_terms(
      first,
      end,
      condition,
      local_target,
      last_target,
      |lift, start, test| lift.inline_guard_operand(start, test, depth),
    )
  }

  fn join_guard_terms(
    &mut self,
    first: usize,
    end: usize,
    first_condition: Expr,
    local_target: impl Fn(usize) -> usize,
    last_target: usize,
    mut operand: impl FnMut(&mut Self, usize, usize) -> Option<(Expr, Registers)>,
  ) -> Option<(usize, Condition)> {
    let first_target = self.target(first + 1)?;
    let first_jump = local_target(first_target);
    if first_jump <= first + 2 || first_jump > last_target {
      return None;
    }
    let mut groups = GuardReducer::new();
    groups.push(first + 2, first_jump, first_condition, join_predicates);
    let mut start = first + 2;
    let mut following = Vec::new();
    let mut best = None;
    // Long dispatch conditions can share one arm across dozens of tests.
    // Bound the resulting expression's nesting depth.
    for _ in 1..MAX_GUARD_TERMS {
      let Some(test) = self.next_guard_test(start, end) else {
        break;
      };
      let target = self.target(test + 1)?;
      let jump = local_target(target);
      let fallthrough = test + 2;
      if jump <= fallthrough || jump > last_target || self.crosses_loop_header(first, fallthrough) {
        break;
      }
      // A short-circuit assignment at the end of an arm skips to
      // its closing JMP. The enclosing guard skips the JMP too.
      // Combining those tests would thread both edges to the same PC.
      if self.optimization == OptimizationLevel::Roundtrip
        && jump == first_jump
        && target == jump
        && first_target != target
        && self.plain_jump_target(target) == Some(first_target)
        && matches!(self.ins(test), Some((Op::Test, r, ..))
          if self.graph.value_destination(jump - 1) == Some(r))
      {
        break;
      }
      let Some((condition, written)) = operand(self, start, test) else {
        break;
      };
      // With a bare return the compiler records the number of live
      // locals in the arm. A later test initialized one of those slots,
      // so keep its declaration inside the earlier guard.
      if self.optimization == OptimizationLevel::Roundtrip
        && jump == first_jump
        && self
          .bare_return_base(fallthrough)
          .is_some_and(|base| written & Registers::below(base) != Registers::EMPTY)
      {
        break;
      }
      following.push(InlinedTest::new(start..test, written));
      groups.push(fallthrough, jump, condition, join_predicates);
      if let Some((_, condition)) = groups.reduced() {
        best = Some((test, condition.clone(), following.len()));
      }
      start = fallthrough;
    }
    // A trial can consume operands beyond the last complete reduction.
    let (last, expr, accepted) = best?;
    following.truncate(accepted);
    Some((last, self.condition_with_terms(first, expr, following)))
  }

  pub(super) fn repeat_condition(
    &mut self,
    start: usize,
    restart: usize,
    latch: usize,
    depth: usize,
  ) -> Option<(Condition, Option<usize>)> {
    let exit = latch + 1;
    let first = self.next_guard_test(start, exit)?;
    let (first_condition, written) = self.inline_guard_operand(start, first, depth)?;
    let condition = if first + 1 == latch {
      self.condition(first, first_condition)
    } else {
      // False edges go to the header or to the CLOSE before reentry.
      // During guard reduction they all share a virtual forward exit.
      let false_exit = exit + 1;
      let (last, condition) = self.join_guard_terms(
        first,
        exit,
        first_condition,
        |target| match target {
          target if target == restart => false_exit,
          target if target <= exit => target,
          _ => usize::MAX,
        },
        false_exit,
        |lift, start, test| lift.inline_guard_operand(start, test, depth),
      )?;
      if last + 1 != latch {
        return None;
      }
      condition
    };
    self.finish_repeat_test(condition, start, written)
  }

  pub(super) fn finish_repeat_test(
    &self,
    mut condition: Condition,
    start: usize,
    written: Registers,
  ) -> Option<(Condition, Option<usize>)> {
    let base = match condition.include_setup(start, written) {
      TestFrame::Direct => super::retained_repeat_test_base(&condition),
      TestFrame::Temporary(base) => Some(base),
      TestFrame::Unknown => return None,
    };
    if let Some(base) = base.filter(|_| self.optimization == OptimizationLevel::Roundtrip) {
      reserve_condition_inputs(&mut condition.expr, base);
    }
    Some((condition, base))
  }

  pub(super) fn terminal_else_break(
    &mut self,
    start: usize,
    end: usize,
    exit: usize,
    depth: usize,
    local_target: impl Fn(usize) -> usize,
  ) -> Option<(usize, Vec<Stmt>)> {
    let jumps_to_exit = |lift: &Self, pc| {
      matches!(lift.ins(pc), Some((Op::Jmp, ..)))
        && lift.target(pc).map(&local_target) == Some(exit)
    };
    // A break at the start of an else arm absorbs pending false jumps.
    // The jump over that arm remains even when the else break is unreachable.
    // That jump can itself be forwarded by a jump in the enclosing arm.
    for then_end in start..end.saturating_sub(1) {
      let after = then_end + 2;
      // Lua 5.5 reserves a CLOSE for an explicit goto. It cannot
      // encode the implicit jump over an else arm.
      if !matches!(self.ins(then_end), Some((Op::Jmp, ..)))
        || self.f.code[then_end].origin == crate::bytecode::WordOrigin::ReservedClose
        || !jumps_to_exit(self, then_end + 1)
        || !self
          .target(then_end)
          .is_some_and(|target| self.exit_targets(after).contains(&target))
        || self.cuts_loop(start, after)
        || self.has_external_entry(start, after)
        || self.has_edge(start..then_end, then_end + 1..after)
      {
        continue;
      }
      if (start..then_end)
        .any(|pc| self.ins(pc).is_some_and(|(op, ..)| op.is_test()) && jumps_to_exit(self, pc + 1))
      {
        // A test in the body can have its own break before an outer
        // else-break. The outer skip either reaches the latch on a
        // direct branch or follows the inner skip and break pair.
        // A jump back to the test itself belongs to a while header.
        let at_latch = self.f.compiler.breaks == crate::dialect::BreakMode::DirectBranch
          && after == end
          && self
            .unconditional_back_edge(after)
            .is_some_and(|head| head < start);
        let nested = then_end >= start + 3
          && !self.f.code[then_end - 3].op.is_test()
          && jumps_to_exit(self, then_end - 1)
          && self.plain_jump_target(then_end - 2) == self.plain_jump_target(then_end);
        let loop_header = self
          .unconditional_back_edge(after)
          .is_some_and(|head| head + 2 == start);
        if loop_header || !(at_latch || nested) {
          continue;
        }
      }
      let saved = self.attempt.checkpoint();
      if let Some(body) = self.region(start, then_end, depth, Some(exit)) {
        return Some((after, body));
      }
      self.attempt.restore(saved);
    }
    None
  }

  // A break immediately after an if can absorb its failed test. The
  // break can end an enclosing arm without ending the whole loop body.
  pub(super) fn terminal_shared_break(
    &mut self,
    start: usize,
    end: usize,
    exit: usize,
    depth: usize,
    local_target: impl Fn(usize) -> usize,
  ) -> Option<Vec<Stmt>> {
    let last = end.checked_sub(1)?;
    if start >= last
      || !matches!(self.ins(last), Some((Op::Jmp, ..)))
      || self.target(last).map(local_target) != Some(exit)
      || self.has_external_entry(start, end)
    {
      return None;
    }
    let saved = self.attempt.checkpoint();
    let body = self.region(start, last, depth, Some(exit));
    if body.is_none() {
      self.attempt.restore(saved);
    }
    body
  }

  // A choice used as a table receiver, as in (a or b)[key], joins at
  // GETTABLE. The following test consumes the field in the same slot.
  pub(super) fn tests_choice_field(&self, join: usize, slot: usize) -> bool {
    matches!(self.ins(join), Some((Op::GetTable, dst, table, ..)) if dst == slot && table == slot)
      && matches!(self.ins(join + 1), Some((Op::Test, tested, ..)) if tested == slot)
  }

  pub(super) fn next_guard_test(&self, start: usize, end: usize) -> Option<usize> {
    let stop = end.saturating_sub(1).min(start + MAX_GUARD_SETUP);
    let mut pc = start;
    let mut tables = Registers::EMPTY;
    while pc < stop {
      let (op, dst, _, _, prototype) = self.ins(pc)?;
      if op.is_test() {
        if let Some(consumer) = (operands::AnalyzeBooleanOperand { stop }).analyze((self, pc)) {
          pc = consumer;
          continue;
        }
        if let Some(consumer) = (operands::AnalyzeChoiceOperand { stop }).analyze((self, pc)) {
          return Some(consumer);
        }
        return (op != Op::TestSet && self.ins(pc + 1)?.0 == Op::Jmp).then_some(pc);
      }
      if op == Op::Closure {
        // These instructions bind the closure's upvalues. They are part of
        // the operand's allocation, rather than instructions to evaluate.
        tables &= !slot(dst);
        pc += 1 + usize::from(self.f.children.get(prototype)?.signature.upvalues);
      } else if self.optimization == OptimizationLevel::Roundtrip
        && matches!(op, Op::SetTable | Op::SetList)
        && tables.contains(dst)
      {
        // Field writes and list batches can both complete a table argument.
        pc = self.graph.lift(pc).ok()?.end;
      } else if let Some(destination) = self.graph.value_destination(pc) {
        tables &= !slot(destination);
        if op == Op::NewTable {
          tables |= slot(destination);
        }
        pc += 1;
      } else {
        break;
      }
    }
    None
  }

  fn continues_guard(&self, test: usize) -> bool {
    let Some(jump) = self.target(test + 1).filter(|&jump| jump > test + 2) else {
      return false;
    };
    self
      .next_guard_test(test + 2, self.f.code.len())
      .is_some_and(|next| {
        self
          .target(next + 1)
          .is_some_and(|target| target > next + 2 && (target == jump || jump == next + 2))
      })
  }

  fn guard_operand(&mut self, start: usize, test: usize, depth: usize) -> Option<Expr> {
    self
      .inline_guard_operand(start, test, depth)
      .map(|(condition, _)| condition)
  }

  pub(super) fn inline_guard_operand(
    &mut self,
    start: usize,
    test: usize,
    depth: usize,
  ) -> Option<(Expr, Registers)> {
    // A later test can use a local introduced inside the preceding arm.
    let predicate = self.branch_predicate(test)?;
    let (cond, written) = self.inline_operand(start, test, predicate, depth)?;
    self.dead_on_edges(test, written).then_some((cond, written))
  }

  pub(super) fn inline_operand(
    &mut self,
    start: usize,
    end: usize,
    operand: Expr,
    depth: usize,
  ) -> Option<(Expr, Registers)> {
    // A choice ending at this boundary still supplies the outside
    // consumer. Pass its required slots into the nested region so a
    // single in-place test can be distinguished from a discarded guard.
    let setup = (LowerOperandRegion {
      results: operand.reads(),
    })
    .apply(RegionInput {
      lift: self,
      start,
      end,
      depth: depth + 1,
      loop_exit: None,
    })?;
    if setup.continuation != end {
      return None;
    }
    self.fold_operand_setup(start, end, setup.statements, operand)
  }

  fn fold_operand_setup(
    &self,
    start: usize,
    end: usize,
    setup: Vec<Stmt>,
    operand: Expr,
  ) -> Option<(Expr, Registers)> {
    let captured = self.captured_at(start);
    if setup.iter().any(|stmt| {
      matches!(stmt, Stmt::List(..))
        || matches!(stmt, Stmt::Set(to, _) if matches!(to.as_slice(), [Expr::Field(..)]))
    }) {
      return (operands::FoldConstructorOperand {
        instructions: start..end,
        captured,
      })
      .apply((self, setup, operand));
    }
    let mut consumer = Stmt::synthetic_return(vec![operand]);
    let mut written = Registers::EMPTY;
    for stmt in setup.into_iter().rev() {
      let Stmt::Set(lhs, rhs) = stmt else {
        return None;
      };
      let [value] = rhs.as_slice() else {
        return None;
      };
      // LOADNIL can fill several consecutive arguments of a call.
      // Each slot must be consumed and dead on all outgoing edges.
      if lhs.len() != 1 && (!matches!(value, Expr::Nil) || lhs.is_empty()) {
        return None;
      }
      for target in lhs.iter().rev() {
        let Expr::Reg(r) = target else {
          return None;
        };
        // A slot subject to CLOSE may still need a table cell when
        // scopes are recovered.
        if !crate::simplify::substitute_with_cells(
          &mut consumer,
          *r,
          value,
          captured,
          self.attempt.possible_cells,
        ) {
          return None;
        }
        written |= slot(*r);
      }
      // SELF saved the receiver for both lookup and the first argument.
      // Merge that pair before substituting the receiver's producer.
      if matches!(value, Expr::Field(..)) {
        let Stmt::Return { values, .. } = &mut consumer else {
          unreachable!()
        };
        crate::simplify::simplify_expr(
          &mut values[0],
          captured,
          self.f.constant_pool(),
          self.optimization,
        );
      }
    }
    let Stmt::Return { mut values, .. } = consumer else {
      unreachable!()
    };
    Some((values.pop()?, written))
  }
}

pub(super) fn raise_guard(
  guard: &GuardExpr,
  operand: &mut impl FnMut(usize, usize) -> Option<Expr>,
) -> Option<Expr> {
  match guard {
    GuardExpr::Test { start, test } => operand(*start, *test),
    GuardExpr::Join(op, left, right) => {
      let left = raise_guard(left, operand)?;
      let right = raise_guard(right, operand)?;
      Some(join_predicates(*op, left, right))
    }
  }
}

pub(super) fn join_predicates(op: ShortCircuit, left: Expr, right: Expr) -> Expr {
  match op {
    ShortCircuit::And => binary("and", left, right),
    ShortCircuit::Or => binary("or", invert_guard(left), right),
  }
}

// Temps in each condition term start above the same locals. Folding a
// producer of one of those locals into the test would shift that frame.
pub(super) fn reserve_condition_inputs(value: &mut Expr, base: usize) {
  match value {
    Expr::Reg(slot) if *slot < base => *value = Expr::RetainedLocal(*slot),
    Expr::Field(left, right) | Expr::Binary(_, left, right, _) => {
      reserve_condition_inputs(left, base);
      reserve_condition_inputs(right, base);
    }
    Expr::Unary(_, inner) | Expr::Spread(inner) | Expr::SingleResult(inner) => {
      reserve_condition_inputs(inner, base);
    }
    Expr::Call(callee, args, _) | Expr::Method(callee, _, args, _) => {
      reserve_condition_inputs(callee, base);
      for arg in args {
        reserve_condition_inputs(arg, base);
      }
    }
    Expr::Table { fields, .. } => {
      for (key, field) in fields {
        if let Some(key) = key {
          reserve_condition_inputs(key, base);
        }
        reserve_condition_inputs(field, base);
      }
    }
    _ => {}
  }
}

// Only used in truth tests. Push the inversion down to the leaves so a
// grouped pair of comparisons can render as e.g. "a == b and c == d".
pub(crate) fn invert_guard(e: Expr) -> Expr {
  match e {
    Expr::Binary("and", a, b, _) => binary("or", invert_guard(*a), invert_guard(*b)),
    Expr::Binary("or", a, b, _) => binary("and", invert_guard(*a), invert_guard(*b)),
    e => negate(e),
  }
}
