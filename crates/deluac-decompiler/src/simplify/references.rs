//! A temporary may be overwritten as soon as its value is consumed. A
//! local can keep the value alive through later callbacks in the same
//! expression, including metamethods. Weak tables expose the difference.
use super::allocation::{
  choice_tests_register, direct_guard_frame, first_choice_operand, first_test, guard_call_at,
  operand_frame_base,
};
use crate::ir::{EvaluationLayout, Expr, Stmt, UnaryOp};
use crate::source::OptimizationLevel;
use Expr::*;

// A slot used only to prepare an instruction is free after that
// instruction. A stored local can instead be returned in place.
fn stored_local(prefix: &[Stmt], slot: usize, before_lookup: bool) -> bool {
  for stmt in prefix.iter().rev() {
    match stmt {
      Stmt::Set(to, values) => {
        if matches!(to.as_slice(), [Reg(dst) | RetainedLocal(dst)] if *dst == slot) {
          // A call result may belong to a shorter scope that ends
          // before a lookup reuses the slot. A scalar update has no
          // such operand to take over that slot.
          return matches!(values.as_slice(), [v] if !before_lookup || v.frame_base() != Some(slot));
        }
        if matches!(values.as_slice(), [expr @ Binary("and" | "or", ..)] if super::allocation::direct_choice_read(expr, slot))
        {
          return true;
        }
        if values.iter().any(|v| v.reads().contains(slot))
          && !matches!(values.as_slice(), [v] if local(v, slot))
        {
          return false;
        }
      }
      // An assignment or a read in one arm keeps the binding
      // outside the guard. Nested declarations are excluded.
      Stmt::If(test, yes, no) => {
        if yes
          .iter()
          .chain(no)
          .any(|arm| arm.free_registers().contains(slot))
        {
          return true;
        }
        // The condition alone can consume a short-lived temporary.
        if test.reads().contains(slot) {
          return false;
        }
      }
      _ => return false,
    }
  }
  false
}

// An update that tests a local before preparing a second operand in
// the next slot can leave that slot untouched on one path. Moving the
// initializer into the test can change which slot the operand clears.
fn staged_update(stmt: &Stmt, slot: usize, layout: EvaluationLayout<'_>) -> bool {
  let frames = layout.frames;
  let Stmt::Set(to, values) = stmt else {
    return false;
  };
  let ([Reg(dst)], [expr]) = (to.as_slice(), values.as_slice()) else {
    return false;
  };
  if *dst != slot || !expr.reads().contains(slot) {
    return false;
  }
  match expr {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, _) => {}
    // The outer call or concatenation owns its entire frame. Its
    // nested operands can start higher even without a separate local.
    Binary("and" | "or", _, right, _) if right.frame_base() != Some(slot) => {}
    _ => return false,
  }
  // A constant outside the RK range needs a register even in a
  // comparison with the result itself.
  let simple = |v: &Expr| v.as_rk().is_some() || matches!(v, Nil | Bool(_));
  let direct = match first_test(expr) {
    Reg(_) | RetainedLocal(_) => true,
    Binary("==" | "~=", x, y, _) => simple(x) && simple(y),
    _ => false,
  };
  direct
    && to.first_operand_slot(layout) == Some(slot + 1)
    && (frames.is_empty()
      || to
        .range()
        .and_then(|s| frames.get(s.start))
        .is_some_and(|frame| frame.observes_slot(slot + 1)))
}

// Lua can fold boolean operations on literals into one immediate
// operand. A boolean update can still refer to its previous slot.
fn literal_operand(value: &Expr, slot: usize) -> bool {
  let literal = |v| literal_operand(v, slot);
  match value {
    // A constant outside the RK range already needs a register,
    // including when used directly inside a constructor.
    K(_) => value.as_rk().is_some(),
    Nil | Bool(_) => true,
    Reg(r) | RetainedLocal(r) => *r == slot,
    RetainedInitializer(v) | Unary(UnaryOp::Not | UnaryOp::MaterializedNot, v) => literal(v),
    Binary("and" | "or", a, b, _) => literal(a) && literal(b),
    _ => false,
  }
}

// Moving a lookup into `return report(1, key)` writes the function
// and the first argument before evaluating the lookup. A metamethod
// can observe an object that those writes would otherwise release.
pub(super) fn keeps_evaluation(
  stmt: &Stmt,
  slot: usize,
  consumer: &Stmt,
  live_out: crate::registers::Registers,
  following: Option<&Stmt>,
  layout: EvaluationLayout<'_>,
  prefix: &[Stmt],
) -> bool {
  let reference_frames = layout.frames;
  let Stmt::Set(to, values) = stmt else {
    return false;
  };
  let ([value], Some(span)) = (values.as_slice(), to.range()) else {
    return false;
  };
  // A test with a shared successor can still read an update.
  // Dropping the write leaves the previous local alive until the
  // next assignment and can move the test above its neighbors.
  if matches!(value, Bool(_))
    && matches!(consumer, Stmt::If(test, yes, no) if yes.is_empty() && no.is_empty()
      && choice_tests_register(test, slot))
    && matches!(following, Some(Stmt::Set(to, _)) if matches!(to.as_slice(), [Reg(r)] if *r == slot))
    && stored_local(prefix, slot, true)
  {
    return true;
  }
  if staged_update(consumer, slot, layout) {
    return true;
  }
  // Only the readable target computes this information.
  let Some(&entry) = reference_frames.get(span.start) else {
    return false;
  };
  // An alias read in a later test can clear the previous occupant
  // before the first test even runs. Keep it on the skipped path too.
  if let Stmt::Set(to, values) = consumer {
    if matches!(value, Nil | Reg(_) | RetainedLocal(_))
      && entry.observes_slot(slot)
      && matches!(to.as_slice(), [Reg(dst)] if *dst == slot)
      && matches!(values.as_slice(), [expr @ Binary("and" | "or", ..)]
        if !choice_tests_register(expr, slot) && super::allocation::direct_choice_read(expr, slot))
    {
      return true;
    }
  }
  // SETTABLE can consume a literal without storing it in the frame.
  // The original write may have released a reference before a key
  // lookup or __newindex, even if a later write reuses the same slot.
  if let Stmt::Set(targets, values) = consumer {
    if literal_operand(value, slot)
      && entry.observes_slot(slot)
      && matches!(targets.as_slice(), [Field(..)])
      && matches!(values.as_slice(), [stored] if local(stored, slot))
      && !entry.requires_register
      && !targets.initializes_record(layout, prefix)
    {
      return true;
    }
  }
  let occupied = usize::from(entry.top) > slot;
  // A previous fold can turn a pair of returns into a short
  // circuit. Its fallback still starts above the tested local.
  if let Stmt::Return {
    site: None,
    values: result,
  } = consumer
  {
    if (entry.observed || entry.observes_slot(slot + 1))
      && matches!(result.as_slice(), [expr] if choice_tests_register(expr, slot) && fallback_call_at(expr, slot + 1))
    {
      return true;
    }
  }
  if let Stmt::Return {
    site: Some(site),
    values: result,
  } = consumer
  {
    // Moving a lookup out of an assignment can make it run one
    // slot higher. The lookup itself can be the first observer of
    // a temporary left by the preceding callee.
    let lookup = (matches!(value, Field(..))
      || matches!(value, Binary("and" | "or", left, right, _)
        if matches!(left.as_ref(), Reg(_) | RetainedLocal(_)) && matches!(right.as_ref(), Field(..))))
      && !value.reads().contains(slot)
      && to.temporary_base(values).is_none();
    if entry.exposes_temporary
      && lookup
      && site.base == slot
      && matches!(result.as_slice(), [r] if local(r, slot))
      && stored_local(prefix, slot, true)
    {
      return true;
    }
    if (entry.observed || entry.holds_temporary && entry.reaches_callback && lookup) && occupied {
      if site.base == slot && matches!(result.as_slice(), [r] if local(r, slot)) {
        if matches!(value, Reg(_) | RetainedLocal(_)) {
          return true;
        }
        // A direct return reads the updated local in place. Returning
        // the expression can add a slot above the local, or lose the
        // temporary used by a short-circuit update. An earlier lookup
        // can observe that change in the size of the frame.
        let changes_frame = match usize::from(entry.top) - slot {
          1 => value.callback_free() || lookup,
          2 => {
            matches!(value, Binary("and" | "or", ..))
              && value.callback_free()
              && to.temporary_base(values) == Some(slot + 1)
          }
          _ => false,
        };
        if changes_frame && stored_local(prefix, slot, lookup) {
          return true;
        }
      }
      if site.base == slot + 1 && matches!(result.as_slice(), [Binary("and" | "or", ..)]) {
        return true;
      }
    }
    // A call can leave references above its result even if it starts
    // with an empty frame. The return can overwrite one before a lookup.
    let leaves_references = matches!(value, Call(..) | Method(..))
      || reference_frames
        .get(span.end.saturating_sub(1))
        .is_some_and(|frame| usize::from(frame.top) > slot);
    if site.base > slot
      && (occupied || leaves_references)
      && return_observes_frame(result)
      && !(site.base == slot + 1 && fits_call_frame(value, result, slot))
    {
      return true;
    }
  }
  // A guard can overwrite its tested local on every path. Moving its
  // initializer into the test leaves the declaration in place, which
  // allocates an extra slot and can expose a callee's first temporary.
  if (entry.holds_temporary || entry.exposes_temporary)
    && live_out.contains(slot)
    && matches!(consumer, Stmt::If(test, ..) if choice_tests_register(test, slot))
  {
    return true;
  }
  // A guard can be the last read of a local. Its result still
  // holds the slot below the next binding, even when one branch exits.
  // Inlining it would shift subsequent operands and the temporaries
  // they overwrite before a callback.
  if !value.callback_free()
    && !value.is_boolean()
    && matches!(consumer, Stmt::If(test, ..) if choice_tests_register(test, slot))
    && reference_frames
      .get(span.end)
      .is_some_and(|frame| frame.reaches_callback)
    && following
      .and_then(Stmt::local_initializer)
      .is_some_and(|writes| writes.iter().next() == Some(slot + 1))
  {
    return true;
  }
  // The initializer can itself make the slot observable. In particular,
  // a call into an empty frame can leave references above its result.
  if matches!(consumer, Stmt::If(..))
    && (occupied || !value.inert())
    && keeps_test_slot(
      value,
      slot,
      consumer,
      following,
      layout,
      span,
      value.is_boolean()
        && (value.reads().contains(slot) || to.temporary_base(values) == Some(slot)),
    )
  {
    return true;
  }
  if !occupied {
    return false;
  }
  // Parallel assignments can stage a copy even when a field
  // store could use the original local directly. The copy can
  // overwrite a callee's temporary before __newindex, or set
  // the height of the frame seen by an earlier lookup.
  if let (Reg(source) | RetainedLocal(source), Stmt::Set(to, from)) = (value, consumer) {
    if *source < slot
      && entry.observable_temporary()
      && matches!(from.as_slice(), [copy] if local(copy, slot))
      && matches!(to.as_slice(), [target] if matches!(target, Field(..)) || local(target, *source))
    {
      return true;
    }
  }
  // Even a literal or a copy below the new table fixes the slots
  // overwritten by its fields and the next observable operation.
  if entry.holds_temporary && super::allocation::constructor_reads_local(consumer, slot) {
    return true;
  }
  // A nil local can be folded into the test even after one or both
  // of its updates have disappeared. Doing so can move the next lookup
  // down a slot or stage a boolean conversion in the local itself.
  let tested_nil = matches!(value, Nil) && entry.observable_temporary();
  if let Stmt::If(test, yes, no) = consumer {
    // Dead stores can disappear from both arms. A temporary above
    // the tested local may still belong to the next lookup.
    if entry.holds_temporary
      && test.reads().contains(slot)
      && (tested_nil || yes.is_empty() && no.is_empty())
      && following.and_then(operand_frame_base) == Some(slot + 1)
    {
      return true;
    }
  }
  // A literal, register or comparison can be tested without writing
  // the destination. A lookup or call already puts its value there.
  if let Stmt::Set(dst, rhs) = consumer {
    // A downward copy can be the last read of a local. When the
    // following operation still allocates above it, substituting its
    // initializer would move that operation into a callee's frame.
    if entry.holds_temporary
      && matches!((dst.as_slice(), rhs.as_slice()), ([Reg(target)], [source])
        if *target < slot && local(source, slot))
      && following.is_some_and(|stmt| {
        operand_frame_base(stmt).is_some_and(|base| base > slot)
          || stmt
            .local_initializer()
            .is_some_and(|slots| slots.iter().next() == Some(slot + 1))
      })
    {
      return true;
    }
    if let ([Reg(r)], [Binary("and" | "or", first, second, _)]) = (dst.as_slice(), rhs.as_slice()) {
      let staged_literal = matches!(value, Bool(_) | Nil)
        && matches!(first_test(first), Reg(reg) if *reg == slot)
        && (reference_frames
          .get(span.end)
          .is_some_and(|f| f.tests_literal)
          || dst.first_operand_slot(layout) == Some(slot));
      // A comparison can reuse the literal's slot to stage an operand.
      // An explicit local would move that operand up by one slot.
      let reuses_literal = matches!(value, Nil | Bool(_))
        && dst.first_operand_slot(layout) == Some(slot)
        && (matches!(first_test(first), Binary("==" | "~=", _, other, _) if matches!(**other, K(_)))
          || matches!(&**second, Binary("==" | "~=", ..)) && !second.callback_free());
      if *r == slot
        && choice_tests_register(first, slot)
        && !staged_literal
        && !reuses_literal
        && (tested_nil && !second.inert() || !second.callback_free())
        // An explicit NOT followed by a negated test already writes
        // this slot. Splitting the pair can grow the frame instead.
        && !(matches!(value, Unary(UnaryOp::MaterializedNot, _))
          && matches!(first_choice_operand(first), Unary(UnaryOp::Not, inner) if local(inner, slot)))
        && may_skip_write(value)
      {
        return true;
      }
    }
  }
  !value.inert() && changes_order(consumer, slot)
}

// Calling the copied function in its own slot already stages the
// value there. A named alias would push the call one slot higher.
fn staged_callee(test: &Expr, slot: usize) -> bool {
  match test {
    Call(f, _, base) => *base == slot && local(f, slot),
    // SELF stores its receiver beside the method. That copy is an
    // argument to the call, even if its slot becomes a local in an arm.
    Method(receiver, _, _, base) => *base + 1 == slot && local(receiver, slot),
    Field(left, right) | Binary(_, left, right, _) => {
      staged_callee(left, slot) || staged_callee(right, slot)
    }
    Unary(_, value) | SingleResult(value) => staged_callee(value, slot),
    _ => false,
  }
}

// A truth test can consume a value without writing it to the stack.
// Moving the initializer into the test can then move the return down
// one slot. A comparison still needs both its operands.
fn keeps_test_slot(
  value: &Expr,
  slot: usize,
  consumer: &Stmt,
  following: Option<&Stmt>,
  layout: EvaluationLayout<'_>,
  span: &std::ops::Range<usize>,
  releases_input: bool,
) -> bool {
  let frames = layout.frames;
  let Stmt::If(test, yes, no) = consumer else {
    return false;
  };
  if !choice_tests_register(test, slot) {
    // A later test can still control an assignment to the alias. Its
    // first operand is prepared above the local even if it dies here.
    if matches!(value, Reg(_) | RetainedLocal(_) | Nil)
      && test.reads().contains(slot)
      && !staged_callee(test, slot)
      && frames[span.start].observes_slot(slot + 1)
      && yes.iter().chain(no).any(|arm| {
        matches!(arm,
        Stmt::Set(to, _) if to.first_operand_slot(layout) == Some(slot + 1)
          && matches!(to.as_slice(), [Reg(r)] if *r == slot))
      })
    {
      return true;
    }
    // A later term can read the alias after a lookup in the first.
    // Removing it would move that lookup down into the callee slot.
    return matches!(value, Reg(_) | RetainedLocal(_))
      && test.reads().contains(slot)
      && !staged_callee(test, slot)
      && test.temporary_base() == Some(slot + 1)
      && test
        .last_test()
        .and_then(|pc| frames.get(pc))
        .is_some_and(|frame| frame.observed && frame.holds_temporary);
  }

  let base =
    |stmt: &Stmt| operand_frame_base(stmt).or_else(|| super::allocation::branch_frame(stmt));
  let reused = || {
    test.later_term_reuses(slot)
      || [yes.first(), no.first(), following]
        .into_iter()
        .flatten()
        .any(|arm| base(arm) == Some(slot))
  };
  // A comparison needs a value on both paths. Giving its boolean
  // operand a name can lift the next call above its original slot.
  let direct = local(first_test(test), slot);
  if !direct
    && value.is_boolean()
    && (test.retains_write() && yes.is_empty() && no.is_empty() || reused())
  {
    return false;
  }

  // Neither arm reaches the implicit return after two terminal
  // branches. Its base cannot establish reuse of the test slot.
  let returns = |arm: &[Stmt]| matches!(arm.last(), Some(Stmt::Return { .. }));
  let following = following.filter(|_| !returns(yes) || !returns(no));

  // Keep a required literal write inside the test when its arms
  // disappear or the literal already fills the frame. Naming it
  // separately can put the next use above the original top.
  if test.retains_write()
    && (yes.iter().chain(no).all(|s| matches!(s, Stmt::Empty))
      || frames[span.start].holds_temporary && usize::from(frames[span.start].top) == slot + 1)
    && test.prepared_inputs().contains(slot)
    && matches!(value, Bool(_) | Nil | K(_))
    && local(test.tested_value(), slot)
  {
    return false;
  }
  // A later term, either arm or the operation after the join can
  // reuse a literal's slot. Naming it moves the next operand one
  // slot higher, even when Lua skips the test.
  if matches!(
    value,
    Bool(_) | Nil | K(_) | Unary(UnaryOp::Not | UnaryOp::MaterializedNot, _)
  ) && direct
    && test.prepared_inputs().contains(slot)
    && reused()
  {
    return false;
  }

  // The return must consume the condition's original layout. An
  // intervening assignment can reuse the slot for another local.
  let returns = [yes.first(), no.first(), following]
    .into_iter()
    .flatten()
    .filter_map(|arm| {
      let Stmt::Return { site, .. } = arm else {
        return None;
      };
      site.as_ref()
    });
  let above_test = || {
    [yes.first(), no.first(), following]
      .into_iter()
      .flatten()
      .any(|next| {
        base(next) == Some(slot + 1)
          || next
            .local_initializer()
            .is_some_and(|slots| slots.iter().next() == Some(slot + 1))
      })
  };
  // A call on either path can collect while the tested local is live.
  // Keep a Boolean write too, since it can release the original object.
  if !value.inert()
    && test
      .test_positions()
      .next()
      .and_then(|pc| frames.get(pc))
      .is_some_and(|frame| frame.guard_references.contains(&Some(slot as u8)))
    && !reused()
  {
    return true;
  }
  // In "not not x" the first NOT can share a temporary with a
  // return. Naming that temporary would shift the return up.
  if matches!(value, Unary(UnaryOp::MaterializedNot, _))
    && local(first_test(test), slot)
    && (test.observed_result() || matches!(first_choice_operand(test), Unary(UnaryOp::Not, _)))
    && (returns.clone().any(|site| site.base == slot)
      || test.retains_write()
        && test.prepared_inputs().contains(slot)
        && matches!(first_choice_operand(test), Unary(UnaryOp::Not, _))
        && !returns.clone().any(|site| site.base > slot)
        && !above_test())
  {
    return false;
  }
  // Folding the comparison can keep its input alive. Its write still
  // replaces that value after the producer has been folded into it.
  if releases_input && direct && !reused() && frames[span.start].reaches_callback {
    return true;
  }
  // Both an earlier observer of the peak and a later lookup above the
  // result can see a change in the first free register after the guard.
  if test
    .last_test()
    .and_then(|pc| frames.get(pc))
    .is_some_and(|f| f.observable_temporary() || f.reaches_callback && usize::from(f.top) > slot)
    && !reused()
    && above_test()
  {
    return true;
  }
  // An empty test can supply the only reservation at the top. A
  // temporary entirely above the frame cannot be lost by shrinking it.
  if !frames[span.start].holds_temporary && !returns.clone().any(|site| site.base != slot) {
    return false;
  }
  let mut above = returns.filter(|site| site.base == slot + 1);
  // A call also occupies the tested slot. Moving it into the condition
  // can lower the peak set by a later return. Even an earlier lookup in
  // the call arguments can see that change in the function's frame.
  if matches!(
    value,
    Reg(_) | RetainedLocal(_) | Field(..) | Binary("and" | "or", ..) | Call(..) | Method(..)
  ) && above.clone().any(|site| site.after_observer(frames))
  {
    return true;
  }
  if !may_skip_write(value) {
    return false;
  }
  let direct = direct || value.is_boolean();
  let entry = frames[span.start];
  entry.observed && (usize::from(entry.top) == slot + 1 || direct && above.next().is_some())
    || direct && !value.callback_free() && frames.get(span.end).is_some_and(|frame| frame.observed)
}

fn may_skip_write(value: &Expr) -> bool {
  value.is_boolean()
    || matches!(
      value,
      Reg(_) | RetainedLocal(_) | K(_) | Nil | LegacyArgs | Binary("and" | "or", ..)
    )
}

// Ordinary call arguments set the top before entering the callee.
// Operand setup may itself invoke user code, as in a method lookup.
fn return_observes_frame(result: &[Expr]) -> bool {
  if let [Spread(call)] = result {
    if let Call(callee, args, _) = call.as_ref() {
      return !callee.callback_free() || !args.iter().all(Expr::callback_free);
    }
  }
  result.iter().any(|v| match v {
    Spread(inner) => !inner.callback_free(),
    _ => !v.callback_free(),
  })
}

// A method or a call with an argument already reserves the next
// register. Reading its result directly in one operation keeps the
// same stack height during the lookup or operator metamethod.
pub(super) fn fits_call_frame(producer: &Expr, result: &[Expr], slot: usize) -> bool {
  // In f()[key()] the key call already starts one register above
  // the receiver. The destination changes only after the lookup.
  if let (Call(.., base), [Field(owner, key)]) = (producer, result) {
    if *base == slot && local(owner, slot) && key.frame_base() == Some(slot + 1) {
      return true;
    }
  }
  match producer {
    Call(_, args, base) if *base == slot && !args.is_empty() => {}
    Method(.., base) if *base == slot => {}
    _ => return false,
  }
  match result {
    [Unary(_, arg)] => local(arg, slot),
    [Field(a, b) | Binary(_, a, b, _)] => {
      local(a, slot) && matches!(b.as_ref(), Reg(_) | K(_))
        || matches!(a.as_ref(), Reg(_)) && local(b, slot)
    }
    _ => false,
  }
}

fn changes_order(stmt: &Stmt, slot: usize) -> bool {
  // A constructor writes its table first. A call writes its callee
  // first, so forwarding directly into the callee remains possible.
  fn stages(expr: &Expr, slot: usize) -> bool {
    let next = |e: &Expr| stages(e, slot);
    match expr {
      Call(f, args, base) | Method(f, _, args, base) => {
        *base == slot + 1 && args.iter().any(|v| v.reads().contains(slot))
          || next(f)
          || args.iter().any(next)
      }
      Table { base, .. } => *base == slot + 1 && expr.reads().contains(slot),
      Field(a, b) | Binary(_, a, b, _) => next(a) || next(b),
      Spread(x) | Unary(_, x) | SingleResult(x) => next(x),
      _ => false,
    }
  }
  let (values, returning) = match stmt {
    Stmt::Return { site, values } => (values, site.as_ref().is_some_and(|s| s.base == slot + 1)),
    Stmt::Set(to, values) => {
      if matches!(to.as_slice(), [Field(..)])
        && to.temporary_base(values) == Some(slot + 1)
        && values
          .iter()
          .any(|v| matches!(v, Binary("and" | "or", ..)) && choice_tests_register(v, slot))
      {
        return true;
      }
      (values, false)
    }
    _ => return false,
  };
  values.iter().enumerate().any(|(i, v)| {
    returning && (i > 0 || matches!(v, Field(..))) && v.reads().contains(slot) || stages(v, slot)
  })
}

pub(super) fn needs_reference(value: &Expr) -> bool {
  !matches!(value, Nil | Bool(_) | K(_)) && !value.is_boolean()
}

fn local(expr: &Expr, slot: usize) -> bool {
  matches!(expr, Reg(r) | RetainedLocal(r) if *r == slot)
}

// The caller checks that the operand is evaluated once and unconditionally.
// A direct operand remains on the stack through the operation. A derived
// value, such as item.id, may already have displaced item in that slot.
pub(super) fn retains_value(expr: &Expr, slot: usize, later: bool, tail: bool) -> bool {
  if local(expr, slot) {
    return true;
  }
  if let Binary("or", lhs, _, _) = expr {
    // Only nil and false can take the fallback. A collectible value
    // passes straight through a default expression.
    if local(lhs, slot) {
      return true;
    }
  }
  if later {
    return false;
  }
  let nested = |v: &Expr, later| retains_value(v, slot, later, false);
  let operand = |v: &Expr| !v.reads().contains(slot) || local(v, slot);
  match expr {
    Spread(v) => retains_value(v, slot, false, tail),
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, v) | SingleResult(v) => nested(v, false),
    Binary("and" | "or", lhs, rhs, _) => rhs.inert() && nested(lhs, false),
    // Equality against a scalar literal cannot invoke __eq.
    Binary("==" | "~=", lhs, rhs, _) if matches!(**rhs, K(_) | Nil | Bool(_)) => nested(lhs, false),
    Binary("==" | "~=", lhs, rhs, _) if matches!(**lhs, K(_) | Nil | Bool(_)) => nested(rhs, false),
    Unary(_, v) => local(v, slot),
    Field(a, b) | Binary(_, a, b, _) => operand(a) && operand(b),
    Call(f, args, _) | Method(f, _, args, _) if tail => {
      // Only a real tail call releases the caller's frame. During
      // argument evaluation and method lookup the caller is still live.
      // Even a final f() or return (f()) may need the caller's copy.
      // A callable table can clear self and collect inside __call.
      let mut later = false;
      for arg in args.iter().rev() {
        if arg.reads().contains(slot) {
          return nested(arg, later);
        }
        later |= !arg.inert();
      }
      nested(f, later || matches!(expr, Method(..)))
    }
    _ => false,
  }
}

// A callback in a short-circuit expression can see an earlier value via
// a weak table. Follow nested choices and negations to the call frame.
fn fallback_call_at(test: &Expr, base: usize) -> bool {
  match test {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) => fallback_call_at(inner, base),
    Binary("and" | "or", a, b, _) => {
      fallback_call_at(a, base) || guard_call_at(first_test(b), base) || fallback_call_at(b, base)
    }
    _ => false,
  }
}

// Once a call or table is folded, a guard on the earlier binding
// can be nested anywhere in its arguments, fields or keys.
fn tests_operand(e: &Expr, slot: usize) -> bool {
  let nested = |v: &Expr| tests_operand(v, slot);
  match e {
    Binary("and" | "or", lhs, rhs, _) => lhs.reads().contains(slot) || nested(rhs),
    Binary(_, a, b, _) | Field(a, b) => nested(a) || nested(b),
    Unary(_, v) | SingleResult(v) | Spread(v) => nested(v),
    Call(f, args, _) | Method(f, _, args, _) => nested(f) || args.iter().any(nested),
    Table { fields, .. } => fields
      .iter()
      .any(|(k, v)| k.as_ref().is_some_and(nested) || nested(v)),
    _ => false,
  }
}

// A register read below a call, constructor or return frame can keep
// a local alive even when this is its last read. Wait for the full
// return expression before deciding whether it can consume the value.
pub(super) fn keeps_operand(
  slot: usize,
  value: &Expr,
  next: &Stmt,
  following: Option<&Stmt>,
  mode: OptimizationLevel,
) -> bool {
  let readable = mode == OptimizationLevel::Readable;
  if readable && (value.inert() || value.is_boolean()) {
    return false;
  }
  let base = slot + 1;
  let nested = |expr: &Expr| expr.frame_base() == Some(base) && tests_operand(expr, slot);
  let adjacent = || {
    following.is_some_and(|stmt| {
    operand_frame_base(stmt) == Some(base)
      || matches!(stmt, Stmt::Return { site: Some(site), values } if !values.is_empty() && site.base == base)
  })
  };
  match next {
    Stmt::If(test, yes, no) if readable => {
      choice_tests_register(test, slot)
        && (fallback_call_at(test, base)
          || direct_guard_frame(test, yes, no) == Some(base)
          || yes.is_empty() && no.is_empty() && adjacent())
    }
    Stmt::Call {
      base: call,
      expression,
    } => readable && *call == base && expression.reads().contains(slot),
    Stmt::Return { site, values } => {
      let above = readable && site.as_ref().is_some_and(|s| s.base == base);
      values.iter().any(|expr| match expr {
        Table { .. } => nested(expr),
        // A selected key above the local is copied with TESTSET.
        // Folding its producer into the key can lose that copy.
        Field(_, key)
          if site.as_ref().is_some_and(|s| s.base == base)
            && matches!(**key, Binary("and" | "or", ..))
            && choice_tests_register(key, slot) =>
        {
          true
        }
        _ => above && expr.reads().contains(slot),
      })
    }
    Stmt::Set(targets, values) => values.iter().any(|expr| {
      if nested(expr) {
        return true;
      }
      if !choice_tests_register(expr, slot) {
        return false;
      }
      if fallback_call_at(expr, base) {
        return true;
      }
      // The choice produced a new local above the tested value or a
      // store consumed its result before the next temporary was allocated.
      readable
        && (expr.is_boolean() || matches!(expr, Binary("and" | "or", ..)))
        && (matches!(targets.as_slice(), [Reg(dst)] if *dst == base)
          || !targets
            .iter()
            .any(|dst| matches!(dst, Reg(s) if *s == slot))
            && adjacent())
    }),
    _ => false,
  }
}
