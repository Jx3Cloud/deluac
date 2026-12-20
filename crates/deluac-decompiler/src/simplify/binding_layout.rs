//! Evidence that a local's position in the register frame should be retained.
use super::allocation::{
  branch_allocates_at, branch_updates_outer_local_before_call_results, choice_tests_register,
  direct_choice_read, field_store_before_guarded_call, first_arm_frame, first_choice_operand,
  first_test, following_call_at, following_open_call_at, lower_rk, operand_frame_base,
  uses_only_lower_registers,
};
use super::assignments::single_store;
use super::{is_staged_result, live_in, Simplification};
use crate::ir::ReturnSite;
use crate::ir::{Expr, Stmt, UnaryOp};
use crate::registers::Registers as Live;
use crate::source::OptimizationLevel;
use Expr::*;

pub(super) fn keeps_nil_group(slots: &[Expr], next: &Stmt) -> bool {
  // A single LOADNIL can introduce several locals or prepare nil operands.
  // Preserve the whole frame when the next operation doesn't consume them.
  // An allocation above the entire clear still reserves the slot
  // of an overwritten binding. A closure capturing the last nil
  // still starts above every slot in the group, just like a call.
  let frame = operand_frame_base(next)
    .or_else(|| next.closure_initializer())
    .or_else(|| match next {
      Stmt::Set(_, values) => match values.as_slice() {
        [Spread(value)] => value.frame_base(),
        _ => None,
      },
      _ => None,
    });
  if matches!(slots.last(), Some(Reg(last)) if frame == Some(*last + 1)) {
    return true;
  }
  // A copy down from a sibling (including at repeat entry) reads
  // the upper local, not a spare nil operand. Trimming its declaration
  // would replace the copy with a second clear of the lower local.
  let update = match next {
    Stmt::Repeat(body, ..) => body.first(),
    _ => Some(next),
  };
  if let Some((Reg(low), Reg(high) | RetainedLocal(high))) = update.and_then(single_store) {
    if low < high && slots.contains(&Reg(*low)) && slots.contains(&Reg(*high)) {
      return true;
    }
  }
  // Updating a newly cleared local in place still needs the other
  // clears, including one that releases the previous local below it.
  if let Some((Reg(dst), value)) = update.and_then(single_store) {
    if slots.contains(&Reg(*dst)) && value.reads().contains(*dst) {
      return true;
    }
  }
  let inputs = match next {
    Stmt::If(test, ..) => test.reads(),
    Stmt::While(_, test, ..) | Stmt::Repeat(_, test, ..) => test.reads(),
    Stmt::ElseIf(arms, _) => arms.first().map_or(Live::EMPTY, |(test, _)| test.reads()),
    _ => live_in(next, Live::EMPTY, Live::EMPTY),
  };
  // A clear extending past the last operand of a store reserves locals
  // above it. Removing even an unused member changes the range of LOADNIL.
  if matches!(next, Stmt::Set(..))
    && matches!(slots.last(), Some(Reg(last)) if !inputs.contains(*last))
  {
    return true;
  }
  slots
    .iter()
    .all(|slot| matches!(slot,Reg(r) if !inputs.contains(*r)))
}

// A MOVE into a lower slot followed by another copy or an in-place
// operation can be a real assignment. When the slot already held a
// local, removing the intermediate write releases its value too late
// and can lower the operand frame of the next call.
fn keeps_reassignment(
  r: usize,
  value: &Expr,
  prefix: &[Stmt],
  next: &Stmt,
  layout: crate::ir::EvaluationLayout<'_>,
) -> bool {
  let (dst, operand) = match next {
    Stmt::Return {
      values,
      site: Some(site),
    } if values.len() == 1 && site.base == r => (r, &values[0]),
    _ => {
      let Some((Reg(dst), operand)) = single_store(next) else {
        return false;
      };
      (*dst, operand)
    }
  };
  // An active local would force a later tested operand into a
  // higher temporary. If it was prepared in this very slot, the
  // initial literal and the choice belong to one initializer.
  if dst == r
    && matches!(value, Bool(_) | Nil)
    && matches!(operand, Binary("and" | "or", ..))
    && matches!(first_test(operand), Reg(s) if *s == r)
    && matches!(next, Stmt::Set(to, _) if to.first_operand_slot(layout) == Some(r))
  {
    return false;
  }
  // The right operand can be skipped. An unconditional store above
  // the destination cannot be moved into that operand.
  if dst < r
    && matches!(operand, Binary("and" | "or", ..))
    && !choice_tests_register(operand, r)
    && direct_choice_read(operand, r)
  {
    return true;
  }
  let consumes = dst <= r
    && match operand {
      Reg(s) | RetainedLocal(s) => dst < r && *s == r,
      Unary(UnaryOp::Not | UnaryOp::MaterializedNot, _) | Binary("and" | "or", ..) => {
        choice_tests_register(operand, r)
      }
      _ => false,
    };
  if !consumes
    || !(value.callback_free()
      || dst < r && matches!(value, Field(..))
      || value.frame_base().is_some_and(|base| base > r))
  {
    return false;
  }
  for stmt in prefix.iter().rev() {
    if let Stmt::Call { base, .. } = stmt {
      // A call at r + 1 can be the last use of a shorter scope.
      // A later test can reuse r for its own operands. A higher
      // call also leaves a neighboring local above the update.
      let copy = matches!(operand, Reg(_) | RetainedLocal(_));
      return *base == r + 1 && (copy || dst == r) || dst < r && *base > r + 1;
    }
    let Some((Reg(prior), _)) = single_store(stmt) else {
      return false;
    };
    if *prior <= r {
      return *prior == r;
    }
  }
  false
}

pub(super) fn keeps_consumed_binding(
  r: &usize,
  value: &Expr,
  remaining: &[Stmt],
  next: &Stmt,
  following: &[(Stmt, Live)],
  settings: &Simplification<'_>,
) -> bool {
  if keeps_reassignment(*r, value, remaining, next, settings.evaluation) {
    return true;
  }
  if settings.optimization == OptimizationLevel::Roundtrip {
    // An explicit test between the copy and a boolean load must still
    // read the copied slot during roundtrip. When a callback can see
    // this frame, use the recorded operand positions instead.
    if settings.evaluation.frames.is_empty()
      && (matches!(value, Reg(src) | RetainedLocal(src) if src < r) || matches!(value, Nil))
      && matches!(next, Stmt::If(test, ..) if choice_tests_register(test, *r))
      && matches!(following.last().and_then(|(stmt, _)| single_store(stmt)),
        Some((Reg(dst), Bool(_) | RetainedInitializer(_))) if dst == r)
    {
      return true;
    }
    // NOT after the join reads the selected operand in its own slot.
    // In "not (x and y)" the compiler can instead invert the test
    // and assign a boolean on the edge that skipped y.
    if matches!(value, Binary("and" | "or", ..)) {
      let operand = match next {
        Stmt::Return {
          values,
          site: Some(site),
        } if values.len() == 1 && site.base == *r => Some(&values[0]),
        _ => single_store(next).and_then(|(target, value)| (target == &Reg(*r)).then_some(value)),
      };
      if matches!(operand, Some(Unary(UnaryOp::MaterializedNot, input))
        if matches!(input.as_ref(), Reg(src) | RetainedLocal(src) if src == r))
      {
        return true;
      }
    }
    // Reassigning a flag after its early return establishes a local.
    // Folding the initial literal into the guard can remove the TEST.
    if matches!(value, Bool(_) | Nil)
      && matches!(next, Stmt::If(test, yes, no) if choice_tests_register(test, *r)
        && yes.iter().chain(no).any(|s| matches!(s, Stmt::Return { .. })))
      && matches!(following.last().and_then(|(stmt, _)| single_store(stmt)),
        Some((Reg(dst), RetainedInitializer(_))) if dst == r)
    {
      return true;
    }
    // SETTABUP could encode the literal directly. When a later
    // assignment reuses the same source slot, keep the local even
    // if the constant pool fills later in the function.
    if !settings.dual_rk
      && matches!(value, K(_) | Bool(_) | Nil)
      && matches!(single_store(next),Some((Global(k),Reg(source))) if source==r && *k<256)
      && matches!(following.last().and_then(|(stmt,_)|single_store(stmt)), Some((Reg(target),_)) if r==target)
    {
      return true;
    }
    // A retained local is tested in its own slot before a fallback.
    // Folding the update into a field store would need a TESTSET to
    // copy that result above the local.
    if matches!(value, Binary("and" | "or", ..))
      && matches!(first_test(value), RetainedLocal(slot) if slot == r)
      && matches!(single_store(next), Some((Field(..), Reg(slot))) if slot == r)
    {
      return true;
    }
    // Keep updates below a returned constructor in front of NEWTABLE.
    if value.reads().contains(*r)
      && matches!(next, Stmt::Return { values, .. }
        if matches!(values.as_slice(), [t @ Table { base, .. }] if base > r && t.reads().contains(*r)))
    {
      return true;
    }
    // A computed key lives just below the value being prepared. An
    // in-place update below that frame addresses an existing local.
    if let Some((Field(receiver, key), stored)) = single_store(next) {
      // Inlining a call into an upvalue table's key can change the
      // capture order. Try the local form under compiler verification.
      // A guarded counter update also fixes the key below the value.
      if matches!(key.as_ref(), Reg(k) if k == r)
        && matches!(receiver.as_ref(), TableUpvalue(_))
        && (settings.try_register_lifetimes
          && matches!(value, Call(.., base) | Method(.., base) if base == r)
          || matches!(stored, Up(_) | Global(_))
            && value.arithmetic_operands().is_some()
            && value.reads().contains(*r)
            && matches!(remaining.last(), Some(Stmt::If(test, ..)) if test.reads().contains(*r)))
      {
        return true;
      }
      // CONCAT starts in its first operand slot. Copying that result
      // down before a store preserves the lower slot as a named key.
      if matches!(key.as_ref(), Reg(k) | RetainedLocal(k) if k == r)
        && (matches!(value, Binary("..", _, _, Some(base)) if base > r)
          || value.reads().contains(*r)
            && (stored.frame_base().is_some_and(|base| base > *r + 1)
              || stored.reads().iter().any(|slot| slot > *r)))
      {
        return true;
      }
    }
    if let Some((Reg(dst), consumer)) = single_store(next) {
      // Lua can skip a known nil or test a copied value directly.
      // A later operand prepared in the tested slot proves that nil
      // starts a choice. A separate local would displace that setup.
      let nil_choice = matches!(value, Nil)
        && matches!(consumer, Binary("and" | "or", ..))
        && matches!(first_test(consumer), Reg(slot) if slot == r)
        && (matches!(consumer, Binary("and", _, right, _) if right.frame_base() == Some(*r))
          || matches!(next, Stmt::Set(to, _) if to.first_operand_slot(settings.evaluation) == Some(*r)));
      if dst == r
        && (matches!(value, Reg(src) | RetainedLocal(src) if src < r) || matches!(value, Nil))
        && matches!(consumer, Binary("and" | "or" | "==" | "~=", ..))
        && !nil_choice
        && (direct_choice_read(consumer, *r)
          || choice_tests_register(consumer, *r)
            && (settings.dual_rk
              || !matches!(value, Nil)
              || !matches!(first_test(consumer), Binary("==" | "~=", _, other, _) if matches!(**other, K(_)))))
      {
        return true;
      }
      // Substituting a numeric literal would let the compiler fold
      // an explicit negation, including the sign change of zero.
      if dst == r
        && matches!(value, K(k) if settings.constants.get(*k).is_some_and(|c| c.is_number()))
        && matches!(consumer, Unary(UnaryOp::Minus, operand) if matches!(operand.as_ref(), Reg(input) if input == r))
      {
        return true;
      }
      // A literal fallback was materialized before a second test
      // on the result. Combining both choices elides the first join.
      if dst == r
        && matches!(value, Binary("or" | "and", _, last, _) if matches!(last.as_ref(), Bool(_)))
        && matches!(consumer, Binary("or" | "and", ..))
        && choice_tests_register(consumer, *r)
      {
        return true;
      }
      // A fallback call above the tested slot, writing back to a
      // lower destination, shows that the test read a local.
      if dst < r
        && choice_tests_register(consumer, *r)
        && matches!(consumer, Binary("and" | "or", _, fallback, _) if {
          let first = fallback.arithmetic_operands().map_or(fallback.as_ref(), |(left, _)| left);
          first.frame_base() == Some(*r + 1)
        })
      {
        return true;
      }
      // The compiler can load a literal straight into the destination.
      // A separate MOVE before a transfer preserves a local binding.
      if dst < r
        && matches!(consumer,Reg(src) if src==r)
        && matches!(value, K(_) | Nil | Bool(_))
        && matches!(
          following.last(),
          Some((Stmt::Label(_) | Stmt::Goto { .. }, _))
        )
      {
        return true;
      }
      // A field expression can write to an existing local directly.
      // A following MOVE records a separate binding for the lookup.
      if dst < r
        && matches!(consumer, Reg(src) if src == r)
        && matches!(value, Field(_, key) if lower_rk(key, *r, settings.cells))
      {
        return true;
      }
      // A field lookup can read a local directly. A separate copy
      // before assigning the field to a lower slot is a binding.
      if dst < r
        && matches!(value,Reg(src) | RetainedLocal(src) if src < r)
        && matches!(consumer,Field(receiver,key) if matches!(receiver.as_ref(), Reg(slot) if slot==r)
          && matches!(key.as_ref(),K(_)))
      {
        return true;
      }
      // Combining updates to a known local evaluates the first one
      // above its slot. A copy to a lower slot also needs its own MOVE.
      let updated_local = match value.arithmetic_operands() {
        Some((Reg(slot), _)) => {
          slot == r && (settings.branch_inputs | settings.iterator_values).contains(*r)
        }
        Some((RetainedLocal(slot), _)) => slot == r,
        _ => false,
      };
      if updated_local
        && dst <= r
        && (matches!(consumer, Binary(..)) && consumer.reads().contains(*r)
          || dst < r && matches!(consumer, Reg(slot) if slot == r))
      {
        return true;
      }
      // An in-place short circuit followed by an alternative into a
      // lower slot reads the updated local before testing the fallback.
      if dst < r
        && matches!(value, Binary("and" | "or", ..))
        && value.reads().contains(*r)
        && matches!(consumer, Binary("and" | "or", left, ..) if matches!(left.as_ref(), Reg(slot) if slot == r))
      {
        return true;
      }
      // A final copy can end the branch or start a descending run.
      // Inlining the staged choice would turn TEST into TESTSET.
      if matches!(value, Binary("or" | "and", ..))
        && dst < r
        && matches!(consumer, Reg(src) if src == r)
        && (following.is_empty()
          || matches!(following.last().and_then(|(stmt, _)| single_store(stmt)),
            Some((Reg(lower), Reg(src))) if lower + 1 == *dst && src + 1 == *r))
      {
        return true;
      }
    }
  }
  if let Stmt::Set(to, from) = next {
    if matches!(to.as_slice(), [Field(..)])
      && matches!(from.as_slice(), [Reg(v)] if v == r)
      && to.stores_below_key(settings.evaluation, *r)
    {
      return true;
    }
  }
  super::references::keeps_operand(
    *r,
    value,
    next,
    following.last().map(|(stmt, _)| stmt),
    settings.optimization,
  ) || keeps_result_slot(r, value, remaining, next, settings)
    || keeps_expression_setup(r, value, next, settings)
    || keeps_branch_slot(r, value, next, settings)
    || keeps_store_operand(*r, value, next, following, settings.cells)
    || keeps_slot_for_following_use(r, value, next, following, settings)
}

fn keeps_result_slot(
  r: &usize,
  value: &Expr,
  remaining: &[Stmt],
  next: &Stmt,
  settings: &Simplification<'_>,
) -> bool {
  let loop_outer_slots = settings.loop_outer_slots;
  let keep_unused_initializers = settings.optimization == OptimizationLevel::Roundtrip;
  // A closure written below its temporary was copied to an existing
  // local. Lua 5.1 can write directly to that local. A capture above it
  // still proves this slot was occupied before creating the closure.
  if let Closure { base, captures, .. } = value {
    let above = captures
      .iter()
      .any(|c| matches!(c,crate::ir::Capture::Local(k) if k > r));
    if keep_unused_initializers && (base > r || above) {
      return true;
    }
  }
  // A call allocates results in temporary slots. A copy to a
  // lower slot is a separate assignment to an existing local,
  // whose lifetime continues after the temporaries are released.
  let assigns_call_result = keep_unused_initializers
    && match value {
      Call(_, _, base) | Method(_, _, _, base) => {
        base > r
          && matches!(next, Stmt::Set(_, values) if matches!(values.as_slice(),
            [value] if value.arithmetic_operands().is_some()))
      }
      Reg(source) => source > r && is_staged_result(remaining, *source, true),
      _ => false,
    };
  // A call result below the return frame is a local. Inlining it
  // would move the first return operand down or reorder a later one.
  if keep_unused_initializers
    && value.frame_base() == Some(*r)
    && matches!(next, Stmt::Return { site: Some(ReturnSite { base, .. }), values }
      if *base == *r + 1 && values.iter().any(|v| v.reads().contains(*r)))
  {
    return true;
  }
  // Reuse a local already returned by the preceding guard.
  let returns_slot = |stmt: &Stmt| matches!(stmt, Stmt::Return { values: v, .. } if matches!(v.as_slice(), [Reg(dst)] if dst == r));
  // A choice held beneath the return expression is a separate local.
  // Inlining a literal can remove its test or change which register is
  // overwritten before invoking a lookup.
  if keep_unused_initializers
    && matches!(value, K(_) | Bool(_) | Nil)
    && matches!(next, Stmt::Return { site: Some(ReturnSite { base, .. }), values }
      if *base == *r + 1 && matches!(values.as_slice(), [Field(_, key)]
        if matches!(key.as_ref(), Binary("or" | "and", ..)) && choice_tests_register(key, *r)))
  {
    return true;
  }
  // A new declaration may occupy higher registers even when their
  // values are never read. A direct result in a slot just cleared
  // below them must use that slot, including on the final return.
  if keep_unused_initializers
    && returns_slot(next)
    && matches!(
      value,
      Field(..) | Binary("==" | "~=" | "<" | "<=" | ">" | ">=", ..)
    )
    && remaining
      .iter()
      .rev()
      .take_while(|stmt| matches!(stmt, Stmt::Set(..)))
      .find(|stmt| stmt.free_registers().contains(*r))
      .is_some_and(|stmt| matches!(single_store(stmt), Some((Reg(slot), Nil)) if slot == r))
  {
    return true;
  }
  // A return reads the existing binding after the write. Inlining a
  // literal would allocate its result above the inherited locals.
  let returns_outer_assignment = keep_unused_initializers
    && returns_slot(next)
    && (settings.branch_inputs | loop_outer_slots).contains(*r)
    && matches!(value, K(_) | Bool(_) | Nil);
  // A guard can read or update a local before the last arithmetic
  // update. Keep its original destination for the direct return.
  if keep_unused_initializers
    && returns_slot(next)
    && value.arithmetic_operands().is_some()
    && value.reads().contains(*r)
    && matches!(remaining.last(), Some(guard @ Stmt::If(..)) if guard.free_registers().contains(*r))
  {
    return true;
  }
  let returned_early = returns_slot(next)
    && matches!(remaining.last(), Some(Stmt::If(_, yes, no))
      if [yes, no].into_iter().any(|arm| matches!(arm.as_slice(), [stmt] if returns_slot(stmt))));
  // A completed call result takes this slot. The next write can
  // replace it directly before the return reads the same slot.
  let overwrites_call_result = keep_unused_initializers
    && returns_slot(next)
    && !value.reads().contains(*r)
    && matches!(remaining.last(), Some(Stmt::Set(to, from))
      if matches!((to.as_slice(), from.as_slice()),
        ([Reg(dst)], [Call(_, _, base) | Method(_, _, _, base)])
          if dst == r && base == r));
  // A call can overwrite a local just before returning it.
  // Keep that assignment so the compiler reserves the original slot.
  let outer_slot = loop_outer_slots.contains(*r);
  let returns_reassigned_local = keep_unused_initializers
    && returns_slot(next)
    && (matches!(value, Call(..) | Method(..))
      || matches!((value, remaining.last()), (Reg(src), Some(Stmt::Set(to, from)))
        if (*src == *r + 1 || outer_slot && *src > *r)
          && matches!((to.as_slice(), from.as_slice()),
            ([Reg(dst)], [Call(..) | Method(..)]) if dst == src)))
    && (outer_slot
      || matches!(remaining.iter().rfind(|stmt| stmt.free_registers().contains(*r)),
        Some(Stmt::Set(to, from)) if matches!((to.as_slice(), from.as_slice()),
          ([Reg(dst)], [initial]) if dst == r && (matches!(initial, K(_) | Bool(_))
            || matches!(initial, Table { fields, .. } if fields.is_empty())))));
  // In a = test and value or a, the fallback keeps the destination
  // in place. Inlining the assignment into its next use would make
  // Lua copy the old value to a temporary on the fallback edge.
  let mut fallback = value;
  while let Binary("and" | "or", _, next, _) = fallback {
    fallback = next;
  }
  let retains_fallback =
    matches!(value, Binary("and" | "or", ..)) && matches!(fallback, RetainedLocal(dst) if dst == r);
  // A direct return can read a local updated by a choice, or a
  // separate result compiled above its prepared operand.
  // TESTSET can read a retained operand directly below the result.
  // The operand already occupies its own local. The choice above it
  // is the return expression, so it needs no second declaration.
  let staged_choice = || {
    matches!(remaining.last(), Some(Stmt::Set(to, _))
    if matches!(to.as_slice(), [Reg(prior)] if *prior + 1 == *r && value.reads().contains(*prior)
      && !matches!(value, Binary(_, lhs, ..) if matches!(lhs.as_ref(), RetainedLocal(src) if src == prior))))
  };
  let before_choice_return = matches!(next, Stmt::Return { site: Some(ReturnSite { base, .. }), values }
      if *base == *r && matches!(values.as_slice(), [Reg(dst)] if dst == r))
    && (retains_fallback
      || keep_unused_initializers
        && matches!(value, Binary("and" | "or", ..))
        && (value.reads().contains(*r) || staged_choice()));
  // A table and its key in lower locals can use the source register
  // directly. The extra MOVE therefore belongs to a binding of its own.
  let indexed_copy = keep_unused_initializers
    && matches!(value, Reg(_) | RetainedLocal(_))
    && matches!(next, Stmt::Set(to, from)
      if matches!((to.as_slice(), from.as_slice()), ([Field(table, key)], [Reg(v) | RetainedLocal(v)])
        if v == r && matches!(table.as_ref(), Reg(t) | RetainedLocal(t) if t < r)
        && super::allocation::lower_rk(key, *r, Live::EMPTY)));
  indexed_copy
    || keep_unused_initializers && retains_fallback
    || assigns_call_result
    || returns_outer_assignment
    || returned_early
    || returns_reassigned_local
    || overwrites_call_result
    || before_choice_return
}

fn uses_next_slot(stmt: &Stmt, register: usize) -> bool {
  match stmt {
    Stmt::For(.., frame) | Stmt::Each(.., frame) => frame.base == register + 1,
    Stmt::Return {
      site: Some(ReturnSite { base, .. }),
      values,
    } => *base == register + 1 && !values.is_empty(),
    // A computed assignment target can use the guard's slot as
    // its own temporary before the constructor allocates a slot.
    // A constant key above the RK limit also needs a register.
    Stmt::Set(to, values) => matches!((to.as_slice(), values.as_slice()),
      ([Field(receiver, key)], [Table {base, ..}]) if *base == register + 1
        && matches!(receiver.as_ref(), Reg(_) | RetainedLocal(_))
        && lower_rk(key, 256, Live::EMPTY)),
    _ => false,
  }
}

fn keeps_expression_setup(
  r: &usize,
  value: &Expr,
  next: &Stmt,
  settings: &Simplification<'_>,
) -> bool {
  let constants = settings.constants;
  let keep_unused_initializers = settings.optimization == OptimizationLevel::Roundtrip;
  // A boolean or short-circuit value has already met at its
  // result slot. Inlining the next truth test, including the
  // first term of a compound guard, would remove that join.
  let before_stored_guard = keep_unused_initializers
    && matches!(
      value,
      Binary("and" | "or" | "==" | "~=" | "<" | "<=" | ">" | ">=", ..)
    )
    && matches!(next, Stmt::If(test, ..)
      if matches!(first_test(test), Reg(tested) | RetainedLocal(tested) if tested == r));
  // Before the constant pool fills, the compiler can encode a
  // literal directly here. A separate load preserves its slot.
  let before_rk_operand = keep_unused_initializers
    && constants.len() <= 256
    && matches!(value, K(_))
    && match next {
      Stmt::Set(to, from) => matches!((to.as_slice(), from.as_slice()),
        ([Field(..)], [Reg(source)]) if source == r),
      // EQK/EQI need a register even for two literals. Reuse of that
      // register by the arm proves that the load was temporary.
      Stmt::If(test, yes, no)
        if !settings.dual_rk
          && matches!(first_test(test),
         Binary("==" | "~=", left, right, _) if matches!((&**left, &**right), (Reg(slot), K(_)) | (K(_), Reg(slot)) if slot==r))
          && first_arm_frame(yes, no) == Some(*r) =>
      {
        false
      }
      Stmt::If(test, ..) => matches!(first_test(test),
        // Since Lua 5.4 LT/LE accept only registers or small signed
        // immediates. Loading an arbitrary pool constant is necessary
        // even for a comparison written as a single expression.
        Binary(op @ ("==" | "~=" | "<" | "<=" | ">" | ">="), left, right, _)
          if (settings.dual_rk || matches!(*op,"=="|"~=")) && [left, right].iter().any(|value| matches!(value.as_ref(), Reg(slot) if slot == r))),
      _ => false,
    };
  // NEWTABLE must follow the key's call. Inlining the key would
  // evaluate the table first and reverse the original allocations.
  let before_indexed_table = keep_unused_initializers
    && matches!(value, Call(.., base) | Method(.., base) if base == r)
    && matches!(single_store(next), Some((_, Field(table, key)))
      if matches!(table.as_ref(), Table { base, .. } if *base == *r + 1)
        && matches!(key.as_ref(), Reg(index) if index == r));
  // A standalone call already reserves its arguments above the
  // callee. A value read below that frame is a separate binding.
  let before_argument = keep_unused_initializers
    && match next {
      Stmt::Call { base, expression } => *base == *r + 1 && expression.reads().contains(*r),
      // A materialized boolean below an allocated call frame must
      // also keep its slot if the call initializes the next local.
      _ => {
        value.is_boolean()
          && matches!(single_store(next),
        Some((Reg(dst), call @ (Call(..) | Method(..))))
          if *dst == *r + 1 && call.frame_base() == Some(*dst) && call.reads().contains(*r))
      }
    };
  // CONCAT stages the whole operand list above the active locals.
  // A choice already below the first operand must keep its own slot,
  // even when a later operand tests that result only once.
  let before_concat = keep_unused_initializers
    && match next {
      Stmt::Return { values, .. } => {
        matches!(values.as_slice(), [expr @ Binary("..", _, _, Some(base))]
        if *base==*r+1 && expr.reads().contains(*r))
      }
      _ => matches!(single_store(next), Some((_, expr @ Binary("..", _, _, Some(base))))
        if *base == *r + 1 && expr.reads().contains(*r)),
    };
  // A constructor one slot above a copy, call or earlier table
  // must read that value from a local. Inlining would allocate
  // the consumer before the producer.
  let before_constructor = keep_unused_initializers
    && (value.frame_base() == Some(*r) || matches!(value, RetainedLocal(source) if *source < *r))
    && super::allocation::constructor_reads_local(next, *r);
  // The choice is written one slot above its controlling operand.
  // Keep that operand reserved while the choice is evaluated.
  let before_choice = keep_unused_initializers
    && (matches!(
      value,
      Call(..)
        | Method(..)
        | Field(..)
        | Global(_)
        | Up(_)
        | Reg(_)
        | RetainedLocal(_)
        | Binary("and" | "or", ..)
    ) || value.is_boolean())
    && matches!(single_store(next), Some((Reg(dst), choice)) if *dst == *r + 1 && {
      // A surrounding NOT reverses the tests but keeps the result slot.
      let choice = match choice {
        Unary(UnaryOp::Not, inner) => inner.as_ref(),
        value => value,
      };
      matches!(choice, Binary("and" | "or", ..)) && choice_tests_register(choice, *r)
    });
  // Lua skips a literal false or nil on the left of "or", and a truthy
  // literal on the left of "and". Keep the preceding write and its test.
  // Consecutive updates of the same slot also have distinct tests.
  let separate_tests = keep_unused_initializers
    && match super::assignments::single_store(next) {
      Some((Reg(dst), Binary(op @ ("or" | "and"), left, ..)))
        if dst == r && matches!(left.as_ref(), Reg(slot) if slot == r) =>
      {
        matches!(
          (*op, value),
          ("or", Bool(false) | Nil) | ("and", Bool(true) | K(_))
        ) || matches!(value, Binary(prev, ..) if prev == op)
      }
      _ => false,
    };
  // The fallback can read the previous value of the destination.
  let before_call_choice_reassignment = keep_unused_initializers
    && matches!(value, K(_) | Bool(_) | Nil)
    && matches!(next, Stmt::Set(to, from)
      if matches!((to.as_slice(), from.as_slice()),
        ([Reg(dst)], [Binary("or" | "and", left, right, _)])
          if dst == r && matches!(&**left, Call(..) | Method(..))
            && matches!(&**right, Reg(fallback) if fallback == r)));
  // A direct test can absorb a preceding NOT. When the first operand
  // is itself negated, inlining still emits the original instruction.
  let before_negated_choice_reassignment = keep_unused_initializers
    && matches!(value, Unary(UnaryOp::MaterializedNot, _))
    && matches!(next, Stmt::Set(to, from)
      if matches!((to.as_slice(), from.as_slice()),
        ([Reg(dst)], [choice @ Binary("and" | "or", ..)])
          if dst == r && matches!(first_choice_operand(choice), Reg(tested) | RetainedLocal(tested) if tested == r)));
  before_choice
    || separate_tests
    || before_call_choice_reassignment
    || before_negated_choice_reassignment
    || before_constructor
    || before_indexed_table
    || before_argument
    || before_concat
    || before_stored_guard
    || before_rk_operand
}

fn keeps_branch_slot(r: &usize, value: &Expr, next: &Stmt, settings: &Simplification<'_>) -> bool {
  let Stmt::If(test, yes, no) = next else {
    return false;
  };
  if settings.optimization != OptimizationLevel::Roundtrip || !test.reads().contains(*r) {
    return false;
  }
  let cells = settings.cells;
  let direct = choice_tests_register(test, *r);
  let arms = [yes, no];
  // A false or nil guard can be compiled as an unconditional jump.
  // A test in its own slot above the return value is a local.
  if matches!(value, Nil | Bool(false))
    && matches!(&test.expr, Reg(slot) | RetainedLocal(slot) if slot == r)
    && arms.iter().any(|arm| !arm.is_empty())
    && arms.iter().all(|arm| {
      arm.is_empty()
        || matches!(arm.as_slice(), [Stmt::Return { site: Some(site), .. }] if site.base < *r)
    })
  {
    return true;
  }
  // A field read can be the last use of a local before a branch
  // overwrites lower locals. The iterator frame still starts above it.
  if matches!(value, Field(..)) && direct {
    return arms.into_iter().any(|arm| {
      arm
        .iter()
        .find(|stmt| !uses_only_lower_registers(stmt, *r, cells))
        .is_some_and(|stmt| {
          matches!(stmt, Stmt::For(..) | Stmt::Each(..)) && uses_next_slot(stmt, *r)
        })
    });
  }
  let guard_local = matches!(
    value,
    Call(..) | Method(..) | Unary(UnaryOp::Length, _) | Binary("and" | "or", ..)
  ) || value.is_boolean();
  // A branch can reuse a temporary above the guard's local
  // after writing a call result back into an outer local.
  let before_branch_slot = (guard_local || value.arithmetic_operands().is_some())
    && arms.into_iter().any(|arm| {
      arm.first().is_some_and(|stmt| {
        matches!(stmt, Stmt::Set(to, _) if matches!(to.as_slice(), [Reg(dst)] if *dst == *r + 1))
          || uses_next_slot(stmt, *r)
          || (matches!(value, Call(..) | Method(..))
            && direct
            && branch_updates_outer_local_before_call_results(arm, *r))
      })
    });
  // Field stores can precede a call without declaring a local.
  // Use the original call base to keep the guard's slot reserved.
  let before_branch_call = (guard_local || matches!(value, RetainedLocal(_)))
    && arms.into_iter().any(|arm| {
      let first = arm.iter().find(|stmt| !matches!(stmt, Stmt::Set(to, _)
        if to.iter().all(|target| matches!(target, Field(..)))
          && !stmt.free_registers().contains(*r)));
      matches!(first, Some(Stmt::Call { base, .. }) if *base == *r + 1)
        || matches!(value, RetainedLocal(_))
          && matches!(first, Some(Stmt::Return { site: Some(ReturnSite { base, .. }), .. }) if *base == *r + 1)
    });
  // A comparison can consume the results of adjacent calls or a
  // short-circuit expression. The first allocation in an arm tells
  // us whether the tested slot still held a declared local.
  let compared_result = match (value, first_test(test)) {
    (Call(..) | Method(..), Binary(_, left, right, _)) => {
      matches!((left.as_ref(), right.as_ref()), (Reg(_), Reg(_)))
    }
    (Binary("and" | "or", ..), Binary(..)) => true,
    _ => false,
  };
  before_branch_slot
    || before_branch_call
    || (settings.try_register_lifetimes || compared_result)
      && guard_local
      && direct
      && arms
        .into_iter()
        .any(|arm| branch_allocates_at(arm, *r + 1, cells))
}

// A field store can publish a weak reference. When the next frame starts
// above the value, keep the local that owns the last strong reference.
fn keeps_store_operand(
  slot: usize,
  value: &Expr,
  next: &Stmt,
  following: &[(Stmt, Live)],
  cells: Live,
) -> bool {
  // Whether this slot is still occupied depends on where the next
  // allocation starts, even for arithmetic and unary operands.
  let scalar = matches!(value, K(_) | Bool(_) | Nil);
  let Some((Field(table, key), stored)) = single_store(next) else {
    return false;
  };
  // A store can consume the receiver, key or value in this slot.
  // The value may also be computed just above the address. Look
  // past the store for the first allocation that can reuse the slot.
  let direct = |expr: &Expr| matches!(expr, Reg(r) if *r == slot);
  let lower = |expr: &Expr| lower_rk(expr, slot, cells) || matches!(expr, Bool(_) | Nil);
  let lower_table = matches!(table.as_ref(), Reg(t) | RetainedLocal(t) if *t < slot);
  let address = direct(table) && lower(key) || lower_table && direct(key);
  let operand = lower_table && lower(key) && direct(stored)
    || address && (lower(stored) || operand_frame_base(next) == Some(slot + 1));
  operand
    && following
      .iter()
      .rev()
      .find(|(stmt, _)| !uses_only_lower_registers(stmt, slot, cells))
      .is_some_and(|(stmt, _)| {
        // The operand can be any member of a group. A following
        // allocation above the whole group still proves that a
        // lookup used a temporary instead of the stored local.
        operand_frame_base(stmt).or_else(|| super::allocation::branch_frame(stmt)).is_some_and(|base| base > slot)
          || stmt.local_initializer().is_some_and(|s| {
            s.iter().next().is_some_and(|r| r > slot) || scalar && s.contains(slot + 1)
          })
          // A single lookup can write directly to the next local
          // without reserving its own operand frame.
          || matches!(single_store(stmt), Some((Reg(r), Field(..) | Global(_))) if *r > slot)
      })
}

fn keeps_slot_for_following_use(
  r: &usize,
  value: &Expr,
  next: &Stmt,
  following: &[(Stmt, Live)],
  settings: &Simplification<'_>,
) -> bool {
  let Simplification {
    cells,
    try_register_lifetimes,
    ..
  } = *settings;
  let keep_unused_initializers = settings.optimization == OptimizationLevel::Roundtrip;
  // The following statement can still use a slot above the
  // guard's local, including after an arm updates an outer local.
  let before_following_slot = keep_unused_initializers
    && match (next, following.last()) {
      (Stmt::If(test, yes, no), Some((stmt, _))) if test.reads().contains(*r) => {
        let adjacent_call = matches!(stmt, Stmt::Call { base, .. } if *base == *r + 1);
        let adjacent_store = matches!(value, Call(..) | Method(..))
          && matches!(stmt, Stmt::Set(to, from) if to.temporary_base(from) == Some(*r + 1));
        let adjacent_results = matches!(value, Call(..) | Method(..))
          && matches!(stmt, Stmt::Set(to, from)
            if matches!(from.as_slice(), [Call(..) | Method(..)])
              && to.len() > 1 && to.iter().enumerate().all(|(offset, target)|
                matches!(target, Reg(dst) if *dst == *r + 1 + offset)));
        let updates_outer_local = (adjacent_call || adjacent_results || adjacent_store)
          && [yes, no].into_iter().any(|arm| {
            matches!(arm.as_slice(), [Stmt::Set(to, from)]
            if matches!((to.as_slice(), from.as_slice()),
              ([Reg(dst)], [K(_) | Bool(_) | Nil]) if *dst < *r))
          });
        let adjacent_table = matches!(stmt, Stmt::Set(to, from)
          if matches!((to.as_slice(), from.as_slice()),
            ([Reg(dst)], [Table { fields, .. }]) if *dst == *r + 1 && fields.is_empty()));
        let returning_guard = (yes.is_empty() && matches!(no.as_slice(), [Stmt::Return { .. }]))
          || (no.is_empty() && matches!(yes.as_slice(), [Stmt::Return { .. }]));
        // The later condition or its first call can read the
        // value assigned by this guard. The call base shows
        // that the guard's result slot is still reserved.
        let before_flag_guard = if let Stmt::If(later, left, right) = stmt {
          let adjacent_call = [left, right]
            .iter()
            .any(|arm| matches!(arm.first(), Some(Stmt::Call { base, .. }) if *base == *r + 1));
          adjacent_call
            && [yes, no].iter().any(|arm| {
              let [Stmt::Set(to, from)] = arm.as_slice() else {
                return false;
              };
              match (to.as_slice(), from.as_slice()) {
                ([Reg(flag)], [Bool(_)]) if *flag < *r && later.reads().contains(*flag) => true,
                ([Reg(flag)], [K(_) | Bool(_)]) if *flag < *r && !later.reads().contains(*r) => {
                  [left, right].iter().any(|arm| {
                    matches!(arm.first(),
                    Some(Stmt::Call { base, expression })
                      if *base == *r + 1 && expression.reads().contains(*flag))
                  })
                }
                _ => false,
              }
            })
        } else {
          false
        };
        // A later branch can reserve its temporaries above the
        // result of the call checked by the returning guard.
        let before_following_branch = matches!(stmt, Stmt::If(later, left, right)
        if !later.reads().contains(*r) && [left, right].into_iter().any(|arm| {
          arm.first().is_some_and(|entry| uses_next_slot(entry, *r)
            || matches!(entry, Stmt::Call { base, .. } if *base == *r + 1)
            || matches!(entry, Stmt::Set(to, from) if matches!((to.as_slice(), from.as_slice()),
              ([Reg(dst)], [Call(..) | Method(..)]) if *dst == *r + 1)))
        }));
        // A return can still start above the guard result after
        // statements that did not allocate over it.
        let before_later_return = matches!(value, Call(..) | Method(..))
          && yes
            .iter()
            .chain(no)
            .all(|stmt| uses_only_lower_registers(stmt, *r, cells))
          && following
            .iter()
            .rev()
            .find(|(stmt, _)| !uses_only_lower_registers(stmt, *r, cells))
            .is_some_and(|(stmt, _)| {
              matches!(stmt,
              Stmt::Return { site: Some(ReturnSite { base, .. }), values }
                if *base == *r + 1 && values.len() > 1)
            });
        // The following clear starts above the guard's result, even
        // when the branch updates that result for the last time.
        let before_declaration = value.arithmetic_operands().is_some()
          && matches!(stmt, Stmt::Set(to, from) if matches!(to.first(),Some(Reg(first)) if *first == *r + 1)
          && matches!(from.as_slice(),[Nil | RetainedInitializer(_)]))
          && choice_tests_register(test, *r)
          && uses_only_lower_registers(next, *r + 1, cells);
        // A returning guard can be the final read of a local. The next
        // computed result still starts one slot above that local.
        let before_result = returning_guard
          && value.arithmetic_operands().is_some()
          && matches!(stmt, Stmt::Set(to,from) if matches!((to.as_slice(),from.as_slice()),([Reg(slot)],[Field(_,_) | Binary(_,_,_,_)]) if *slot==*r+1));
        // A branch can update its tested local for the last time.
        // The next operand still starts above it, even when neither
        // write is ever read.
        let updates_guard = (value.inert()
          || matches!(value, Field(..)) && choice_tests_register(test, *r))
          && [yes, no].iter().any(
            |arm| matches!(arm.first().and_then(single_store), Some((Reg(slot), _)) if slot == r),
          )
          && (operand_frame_base(stmt) == Some(*r + 1)
            || stmt
              .local_initializer()
              .is_some_and(|slots| slots.iter().next() == Some(*r + 1))
            || live_in(stmt, Live::EMPTY, Live::EMPTY).contains(*r));
        // A short-circuit result tested by a conditional goto still
        // occupies a local if the next frame begins above it.
        let before_continue = matches!(value, Binary("or" | "and", ..))
          && no.is_empty()
          && matches!(yes.as_slice(), [Stmt::Goto { .. }])
          && (operand_frame_base(stmt) == Some(*r + 1)
            || matches!(stmt, Stmt::Set(to, _)
              if matches!(to.first(), Some(Reg(dst)) if *dst == *r + 1)));
        updates_outer_local
          || before_continue
          || updates_guard
          || before_result
          || before_declaration
          || before_later_return
          || matches!(value, Call(..) | Method(..))
            && (adjacent_table
              || before_flag_guard
              || returning_guard
                && (matches!(stmt, Stmt::Set(to, _) if matches!(to.as_slice(), [Reg(dst)] if *dst == *r + 1))
                  || adjacent_call
                  || uses_next_slot(stmt, *r)
                  || before_following_branch))
      }
      // A value read by the store can still reserve a local below
      // the next call, even though the store is its last use.
      (Stmt::Set(to, from), following_stmt) => {
        let receiver_used = matches!(to.as_slice(), [Field(receiver, _)]
          if matches!(receiver.as_ref(), Reg(src) if src == r));
        let receiver_before_loop = (try_register_lifetimes || matches!(value, Field(..)))
          && receiver_used
          && following_stmt.is_some_and(|(stmt, _)| {
            matches!(stmt, Stmt::For(..) | Stmt::Each(..)) && uses_next_slot(stmt, *r)
          });
        // The next statement can allocate above the table
        // even when the field store is the table's last read.
        let stored_receiver = matches!(value, Field(..))
          && following_stmt.is_some_and(|(stmt, _)| operand_frame_base(stmt) == Some(*r + 1));
        let stored_call = matches!(value, Field(..))
          && matches!(from.as_slice(), [Call(.., base) | Method(.., base)] if *base == *r + 1)
          && following_stmt.is_some_and(|(stmt, _)| stmt.local_initializer().is_some());
        let stored_table = matches!(from.as_slice(), [Table { base, .. }] if *base == *r + 1)
          && following_stmt.is_some_and(|(s, _)| operand_frame_base(s) == Some(*r + 1));
        let table_still_allocated = (matches!(value, Table { base, .. } if base == r)
          || matches!(value, Nil | Bool(_) | K(_) | RetainedInitializer(_))
          || stored_call)
          && following_stmt.is_some_and(|(stmt, _)| {
            uses_next_slot(stmt, *r)
              || matches!(stmt, Stmt::Call { base, .. } if *base == *r + 1)
              || stmt.local_initializer().is_some_and(|slots| {
                slots.contains(*r + 1) && slots & Live::below(*r + 1) == Live::EMPTY
              })
          });
        (following_call_at(following, *r + 1)
          || following_open_call_at(following, *r + 1)
          || receiver_before_loop)
          && (matches!(value, Call(..) | Method(..) | Field(..) | Global(_) | Up(_))
            || (try_register_lifetimes || receiver_used)
              && matches!(value, Binary("and" | "or", ..)))
          && (matches!((to.as_slice(), from.as_slice()),
            ([Up(_) | Global(_) | Field(..)], [Reg(src)]) if src == r)
            || receiver_used)
          || receiver_used
            && (stored_receiver
              || table_still_allocated
              || stored_table
              || matches!(value, Up(_)) && field_store_before_guarded_call(following, *r))
      }
      _ => false,
    };
  // A comparison or scalar update can be the last use of a
  // calculated local. Its slot is still occupied when a later
  // operand frame starts immediately above it. Only a direct field
  // lookup can rule out a separate key or receiver temporary.
  let field = keep_unused_initializers
    && matches!(value, Field(receiver, key)
      if lower_rk(receiver, *r, cells) && lower_rk(key, *r, cells));
  let before_arithmetic_use = (field || value.arithmetic_operands().is_some())
    && match next {
      Stmt::If(test, ..) => try_register_lifetimes && choice_tests_register(test, *r),
      Stmt::Set(to, from) => matches!((to.as_slice(), from.as_slice()),
        ([Reg(dst)], [value]) if *dst < *r && value.reads().contains(*r)),
      _ => false,
    }
    && uses_only_lower_registers(next, *r + 1, cells)
    && following
      .iter()
      .rposition(|(stmt, _)| !uses_only_lower_registers(stmt, *r + 1, cells))
      .is_some_and(|index| {
        following_call_at(&following[..=index], *r + 1)
          || (keep_unused_initializers
            && match &following[index].0 {
              Stmt::If(test, yes, no) => {
                test.temporary_base().or_else(|| first_arm_frame(yes, no)) == Some(*r + 1)
              }
              st => uses_next_slot(st, *r),
            })
          || matches!(&following[index].0, Stmt::Set(to, from)
            if matches!((to.as_slice(), from.as_slice()),
              ([Reg(dst)], [Call(_, _, base) | Method(_, _, _, base)])
                if *dst < *r && *base == *r + 1))
      });
  // A materialized comparison can write to a lower local while its
  // call operand remains allocated below the next call's frame.
  let before_comparison_assignment = keep_unused_initializers
    && matches!(value, Call(_, _, base) | Method(_, _, _, base) if base == r)
    && matches!(next, Stmt::Set(to, from)
      if matches!((to.as_slice(), from.as_slice()),
        ([Reg(dst)], [comparison @ Binary("==" | "~=" | "<" | "<=" | ">" | ">=", ..)])
          if dst < r && choice_tests_register(comparison, *r)))
    && following.last().is_some_and(|(stmt, _)| match stmt {
      Stmt::Call { base, .. } => *base == *r + 1,
      Stmt::Set(_, from) => matches!(from.as_slice(),
        [Call(_, _, base) | Method(_, _, _, base)] if *base == *r + 1),
      _ => false,
    });
  // Storing a callback through a copy of a lower local requires a
  // distinct receiver binding. For a call result, check the next frame.
  let before_callback_setup = keep_unused_initializers
    && matches!(next, Stmt::Set(to, from)
      if matches!((to.as_slice(), from.as_slice()),
        ([Field(receiver, key)], [Closure { base, .. }])
          if matches!(&**receiver, Reg(dst) if dst == r)
            && matches!(&**key, K(_)) && *base == *r + 1))
    && match value {
      Reg(src) | RetainedLocal(src) => src < r,
      Call(..) | Method(..) => following_call_at(following, *r + 1),
      _ => false,
    };
  before_following_slot
    || keep_unused_initializers && retained_across_update(*r, value, next, following)
    || before_arithmetic_use
    || before_comparison_assignment
    || before_callback_setup
}

// The value can be read exactly once while assigning into a lower local.
// A new allocation above it distinguishes its binding from a temporary.
fn retained_across_update(r: usize, value: &Expr, next: &Stmt, following: &[(Stmt, Live)]) -> bool {
  let (Stmt::Set(to, from), Some((later, _))) = (next, following.last()) else {
    return false;
  };
  let ([Reg(dst)], [expr]) = (to.as_slice(), from.as_slice()) else {
    return false;
  };
  if *dst >= r {
    return false;
  }
  let adjacent = operand_frame_base(later) == Some(r + 1) || following_call_at(following, r + 1);
  match expr {
    // The next operation still allocates above the source of this
    // MOVE. A literal or a choice could otherwise initialize the
    // destination directly and leave the source slot unoccupied.
    Reg(source) | RetainedLocal(source)
      if *source == r && matches!(value, K(_) | Bool(_) | Nil | Binary("and" | "or", ..)) =>
    {
      adjacent
        || later
          .local_initializer()
          .is_some_and(|slots| slots.iter().next() == Some(r + 1))
    }
    // Taking a length can be the last read of a call result whose
    // slot is still occupied when the next call starts.
    Unary(UnaryOp::Length, input) => {
      adjacent
        && matches!(value, Call(.., base) | Method(.., base) if *base == r)
        && matches!(input.as_ref(), Reg(slot) if *slot == r)
    }
    // The first test selects another computed operand before the
    // fallback. A direct TESTSET into the destination needs no local.
    Binary("and" | "or", left, ..) => {
      adjacent
        && matches!(value, Call(..) | Method(..))
        && matches!(left.as_ref(), Binary("and" | "or", ..))
        && matches!(first_test(expr), Reg(source) | RetainedLocal(source) if *source == r)
    }
    // A statement call starts at the next free slot. For other
    // initializers require an intervening local, since adjacent
    // arithmetic operands can be part of the same expression.
    _ if expr.arithmetic_operands().is_some() => {
      (*dst + 1 < r || matches!(later, Stmt::Call { .. }))
        && matches!(value, Binary(..))
        && expr.reads().contains(r)
        && (adjacent
          || later
            .local_initializer()
            .is_some_and(|slots| slots.iter().next() == Some(r + 1)))
    }
    _ => false,
  }
}
