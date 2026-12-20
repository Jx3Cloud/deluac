//! Simplify nested control flow using the liveness of its enclosing block.
use super::allocation::{locals_below_test_call, loop_branch_reserves_guard};
use super::choices::PlanAssignedChoice;
use super::{before, captures, live_in, simplify, simplify_capture_scope, through, Simplification};
use crate::ir::{Condition, Expr, LocalScopeEnd, Stmt, UnaryOp};
use crate::pass::Plan;
use crate::registers::{range, slot as bit, Registers as Live};
use crate::source::OptimizationLevel;
use Expr::*;

// A leading nil can be the first operand in a short circuit.
// If the arm prepares and consumes a temporary in the tested slot,
// pinning the nil as a separate local would shift that temporary.
fn nil_choice_slot(preceding: &[Stmt], statement: &Stmt) -> Option<usize> {
  use super::assignments::single_store;
  let Stmt::If(test, yes, no) = statement else {
    return None;
  };
  let Reg(slot) = test.expr else { return None };
  let (Reg(initial), Nil) = single_store(preceding.last()?)? else {
    return None;
  };
  let (Reg(dst), result) = single_store(yes.last()?)? else {
    return None;
  };
  let operand = result.frame_base() == Some(slot)
    || yes.len() > 1
      && result.reads().contains(slot)
      && matches!(single_store(&yes[0]), Some((Reg(first), _)) if *first == slot);
  (no.is_empty() && *initial == slot && *dst == slot && operand).then_some(slot)
}

pub(super) fn simplify_children(
  body: &mut [Stmt],
  exit: Live,
  on_break: Live,
  pins: Live,
  settings: &Simplification<'_>,
  suffix: usize,
) {
  let Simplification {
    cells,
    literals,
    parameters,
    loop_outer_slots,
    iterator_values,
    optimization,
    ..
  } = *settings;
  let keep_unused_initializers = optimization == OptimizationLevel::Roundtrip;
  let mut live = exit;
  for index in (0..body.len()).rev() {
    let (preceding, remaining) = body.split_at_mut(index);
    let before_break = keep_unused_initializers && matches!(remaining.get(1), Some(Stmt::Break));
    let (s, rest) = remaining.split_first_mut().unwrap();
    // These children already saw the same live-out values and captures.
    // A guard at the splice can now see its preceding operand setup.
    if index >= suffix && (index != suffix || !matches!(s, Stmt::If(..))) {
      live = live_in(s, live, on_break) | pins;
      continue;
    }
    let across = through(s, live, on_break);
    // A nil declaration before a branch can be assigned several times
    // in one arm. Combining those writes would put its intermediate
    // result above the locals instead of in the declared slot.
    let mut declared_outputs = if keep_unused_initializers && matches!(s, Stmt::If(..)) {
      // Lua 5.1 can omit a leading LOADNIL. Both arms must be
      // present here, since a one-sided test can be the short-circuit
      // evaluation of the return operand itself.
      let returned = match (&*s, rest.first()) {
        (Stmt::If(test, yes, no), Some(Stmt::Return { values, .. }))
          if !yes.is_empty() && !no.is_empty() && test.setup().is_some_and(|r| r.start == 0) =>
        {
          match values.as_slice() {
            [RetainedLocal(slot)]
              if parameters.contains(*slot)
                || settings.entry_nils == crate::dialect::EntryNils::Implicit =>
            {
              bit(*slot)
            }
            _ => Live::EMPTY,
          }
        }
        _ => Live::EMPTY,
      };
      preceding
        .iter()
        .rev()
        .take_while(|stmt| matches!(stmt, Stmt::Set(..)))
        .filter_map(|stmt| match stmt {
          Stmt::Set(_, values) if matches!(values.as_slice(), [Nil | RetainedInitializer(_)]) => {
            stmt.local_initializer()
          }
          _ => None,
        })
        .fold(returned, |a, b| a | b)
        & live
    } else {
      Live::EMPTY
    };
    if declared_outputs != Live::EMPTY {
      if let Some(slot) = nil_choice_slot(preceding, s) {
        declared_outputs &= !bit(slot);
      }
    }
    preserve_updated_local(preceding, s, settings);
    if let Stmt::If(test, ..) = s {
      preserve_tested_copy(preceding.last_mut(), test, rest.first(), settings);
    }
    let preceding = match s {
      Stmt::If(..) => preceding.last(),
      _ => None,
    };
    let visible_iterators = match s {
      Stmt::For(index, ..) => bit(*index),
      Stmt::Each(index, count, ..) => range(*index, *index + *count),
      _ => Live::EMPTY,
    };
    let stored = stored_table_slot(preceding, rest.first());
    let simplify_arm = |arm: &mut Vec<Stmt>, test: Option<&Expr>| {
      retain_branch_update(arm, stored, loop_outer_slots);
      // Keep an unused scalar write on a simple branch. A flag update
      // can share the arm with a write to a live outer local.
      if keep_unused_initializers {
        let needed = live | pins | parameters;
        match arm.as_slice() {
          [Stmt::Set(to, from)]
            if matches!((to.as_slice(), from.as_slice()), ([Reg(slot)], [K(_) | Bool(_)])
              if !needed.contains(*slot)) =>
          {
            return;
          }
          [Stmt::Set(flag, state), Stmt::Set(to, from)]
            if matches!((flag.as_slice(), state.as_slice(), to.as_slice(), from.as_slice()),
              ([Reg(slot)], [Bool(_)], [Reg(outer)], [K(_) | Bool(_) | Nil])
              if *outer < *slot && needed.contains(*outer) && !needed.contains(*slot)) =>
          {
            return;
          }
          _ => {}
        }
      }
      let tested = match test {
        Some(Unary(UnaryOp::Not | UnaryOp::MaterializedNot, operand)) => Some(operand.as_ref()),
        test => test,
      };
      let locals = if keep_unused_initializers {
        tested.map_or(Live::EMPTY, |test| locals_below_test_call(test, preceding))
      } else {
        Live::EMPTY
      };
      let inner = Simplification {
        branch_inputs: across | locals,
        ..*settings
      };
      // A call in the condition bounds the enclosing local frame.
      // A new closure in the arm may capture a higher slot only after
      // that slot has been initialized. Earlier writes are still private.
      let fresh = if locals != Live::EMPTY && pins & !locals != Live::EMPTY {
        captures(arm)
          & pins
          & !(locals | declared_outputs | parameters | before(arm, live, on_break))
      } else {
        Live::EMPTY
      };
      simplify_capture_scope(
        arm,
        live,
        on_break,
        pins | declared_outputs,
        fresh,
        Live::EMPTY,
        &inner,
      );
    };
    match s {
      Stmt::If(test, a, b) => {
        if keep_unused_initializers {
          retain_matching_arm_literals(a, b, live | pins | parameters);
        }
        if keep_unused_initializers && loop_outer_slots != Live::EMPTY {
          if let Binary("==" | "~=" | "<" | "<=" | ">" | ">=", left, right, _) = &mut test.expr {
            for operand in [left, right] {
              if let Reg(slot) = operand.as_ref() {
                if [&*a, &*b]
                  .iter()
                  .any(|arm| loop_branch_reserves_guard(arm, *slot, loop_outer_slots, cells))
                {
                  **operand = RetainedLocal(*slot);
                }
              }
            }
          }
        }
        simplify_arm(a, Some(test));
        simplify_arm(b, Some(test));
      }
      Stmt::ElseIf(arms, tail) => {
        for (test, b) in arms {
          let target = if test.retains_write() {
            OptimizationLevel::Roundtrip
          } else {
            optimization
          };
          super::expressions::simplify_operand(
            &mut test.expr,
            pins,
            literals,
            target,
            settings.evaluation.method_bases,
          );
          simplify_arm(b, Some(test));
        }
        simplify_arm(tail, None);
      }
      Stmt::Locals(_, _, LocalScopeEnd::BeforeReuse) => {}
      Stmt::Locals(slots, b, end) => {
        // Leaving a recovered local scope also closes its own bindings.
        // Retain any outer captures closed at the same instruction.
        if let Some(Stmt::Close {
          slots: closed,
          kind: crate::ir::CloseKind::Scope(_),
          ..
        }) = b.last_mut()
        {
          *closed &= !*slots;
          if *closed == Live::EMPTY {
            b.pop();
          }
        }
        let captured = captures(b);
        // A shared close also covers lower, uncaptured locals. Inlining
        // the call into a store would leave an empty declaration and
        // move the call up a slot, changing a later lookup's frame.
        let declared = if keep_unused_initializers || *end == LocalScopeEnd::Shared {
          b.first()
            .and_then(Stmt::call_initializer)
            .unwrap_or(Live::EMPTY)
            & *slots
        } else {
          Live::EMPTY
        };
        simplify_capture_scope(
          b,
          live & !*slots,
          on_break,
          pins | captured | declared,
          captured & *slots & !pins,
          *slots,
          settings,
        );
      }
      Stmt::For(_, _, b, local) | Stmt::Each(_, _, _, b, local) => {
        // Only registers below the control frame can hold enclosing locals.
        let inner = Simplification {
          loop_outer_slots: loop_outer_slots | Live::below(local.base),
          iterator_values: iterator_values | visible_iterators,
          ..*settings
        };
        // Captures created by the body can already be open on a back edge.
        let body_pins = pins | captures(b) | local.lexical;
        // The iterator analysis proves that these later capture slots
        // are dead at entry and exit. Keep them available for operands
        // even when the enclosing block conservatively marks them live.
        let on_break = live & !local.reusable;

        simplify_capture_scope(
          b,
          across,
          on_break,
          body_pins,
          local.lexical & !pins,
          Live::EMPTY,
          &inner,
        );
      }
      Stmt::Repeat(b, c, _, base) => {
        // A terminal body cannot reach the test at runtime, but its
        // local initializers still determine the test's register frame.
        let bindings = c.reads() & base.map_or(Live::EMPTY, Live::below);
        for stmt in b.iter_mut() {
          if let Stmt::Set(targets, values) = stmt {
            if let [value @ (K(_) | Bool(_) | Nil)] = values.as_mut_slice() {
              if !targets.is_empty()
                && targets
                  .iter()
                  .all(|target| matches!(target, Reg(r) if bindings.contains(*r)))
              {
                *value = RetainedInitializer(Box::new(std::mem::replace(value, Nil)));
              }
            }
          }
        }
        // The last upvalue load can disappear into a comparison. Its
        // temporary still lies above the locals visible at "until".
        let tested_upvalue = match b.last().and_then(super::assignments::single_store) {
          Some((Reg(temp), Up(up))) if super::allocation::choice_tests_register(c, *temp) => {
            Some((*temp, *up))
          }
          _ => None,
        };
        b.push(Stmt::If(
          std::mem::replace(c, Condition::synthetic(Nil)),
          vec![],
          vec![],
        ));
        simplify(b, across | live, live, pins, settings);
        let Some(Stmt::If(value, _, _)) = b.pop() else {
          unreachable!()
        };
        if keep_unused_initializers && base.is_none() {
          let mut operand = &value.expr;
          while let Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) = operand {
            operand = inner;
          }
          if let Call(_, _, call_base) | Method(_, _, _, call_base) = operand {
            // The until call is prepared while the iteration's local
            // declarations are still in scope.
            *base = Some(*call_base);
          } else if let (
            Some((slot, up)),
            Binary("==" | "~=" | "<" | ">" | ">=" | "<=", left, right, _),
          ) = (tested_upvalue, operand)
          {
            if matches!((left.as_ref(), right.as_ref()),
              (Up(u), other) | (other, Up(u)) if *u == up && super::allocation::lower_rk(other, slot, cells))
            {
              *base = Some(slot);
            }
          }
        }
        *c = value;
      }
      Stmt::While(setup, c, b, ..) => {
        simplify(b, across, live, pins, settings);
        // Optimize the operand and its setup together. The temporary branch
        // represents one condition evaluation each time around the loop.
        // If the first standalone call starts just above the tested
        // result, that result occupies a local until the iteration ends.
        // A call embedded in an assignment can follow a computed key.
        let mut tail = before(b, across, live) | live;
        if let (true, Reg(slot), Some(Stmt::Set(to, from)), Some(next)) =
          (keep_unused_initializers, &c.expr, setup.last(), b.first())
        {
          if (matches!(next, Stmt::Call { base, .. } if *base == *slot + 1)
            || next
              .call_initializer()
              .is_some_and(|s| s.iter().next() == Some(*slot + 1)))
            && matches!((to.as_slice(), from.as_slice()),
              ([Reg(dst)], [Call(.., callee) | Method(.., callee)]) if dst == slot && callee == slot)
          {
            tail |= bit(*slot);
          }
        }
        // A field read can introduce a binding before a break test.
        // If the first allocation in the body starts above it, the
        // tested slot must stay reserved even after its last read.
        if let (true, Some(Stmt::Set(to, values))) = (keep_unused_initializers, setup.last()) {
          if let ([Reg(slot)], [Field(..)]) = (to.as_slice(), values.as_slice()) {
            if c.reads().contains(*slot)
              && super::allocation::first_arm_frame(b, &[]) == Some(slot + 1)
            {
              tail |= bit(*slot);
            }
          }
        }
        setup.push(Stmt::If(
          std::mem::replace(c, Condition::synthetic(Nil)),
          vec![],
          vec![],
        ));
        simplify(setup, tail, live, pins, settings);
        if let Some(Stmt::If(value, _, _)) = setup.pop() {
          *c = value
        } else {
          unreachable!()
        }
      }
      _ => {}
    }
    if let Stmt::If(test, yes, no) = s {
      // A test that skips an update at the end of a break arm jumps
      // directly out of the loop. A lazy assignment would join before
      // the break and can move the first field lookup into a temporary.
      let exits_loop = before_break
        && no.is_empty()
        && matches!(yes.as_slice(), [Stmt::Set(to, from)]
          if matches!((to.as_slice(), from.as_slice()), ([Reg(dst)], [Field(..)])
            if super::allocation::choice_tests_register(test, *dst)));
      if !exits_loop {
        if let Some(mut choice) = (PlanAssignedChoice {
          reference_frames: settings.evaluation.frames,
          literals,
          pins,
          parameters,
          optimization,
        })
        .plan((test, yes.as_slice(), no.as_slice()))
        {
          if keep_unused_initializers {
            retain_field_test_slot(&mut choice, preceding, rest.first());
          }
          *s = choice;
        }
      }
    }
    live = live_in(s, live, on_break) | pins;
  }
}

// A table can hold its key or value weakly. The next allocation
// above that slot distinguishes a surviving local from a temporary.
fn stored_table_slot(before: Option<&Stmt>, after: Option<&Stmt>) -> Option<usize> {
  let (Field(_, key), value) = super::assignments::single_store(before?)? else {
    return None;
  };
  let next = after?;
  let base = super::operand_frame_base(next).or_else(|| next.local_initializer()?.iter().next())?;
  let slot = base.checked_sub(1)?;
  [key.as_ref(), value]
    .into_iter()
    .any(|v| matches!(v, Reg(src) | RetainedLocal(src) if *src == slot))
    .then_some(slot)
}

// Clearing an outer loop binding or replacing a stored reference
// keeps the old object alive on the path that skips the update.
fn retain_branch_update(arm: &mut [Stmt], stored: Option<usize>, loop_outer: Live) {
  let slot = match arm.first().and_then(super::assignments::single_store) {
    Some((Reg(r), Nil)) if loop_outer.contains(*r) => *r,
    // A terminating arm need not share the continuation's frame.
    _ if matches!(
      arm.last(),
      Some(Stmt::Return { .. } | Stmt::Break | Stmt::Goto { .. })
    ) =>
    {
      return
    }
    _ => match stored {
      Some(slot) => slot,
      None => return,
    },
  };
  for stmt in arm {
    let Stmt::Set(to, from) = stmt else {
      break;
    };
    if to.as_slice() == [Reg(slot)] {
      // A literal can go straight into the local. An allocated value
      // reaches it by a copy from the temporary above it.
      if matches!(from.as_slice(), [Nil | K(_) | Bool(_)])
        || matches!(from.as_slice(), [Reg(src)] if *src > slot)
      {
        to.as_mut_slice()[0] = RetainedLocal(slot);
      }
      break;
    }
  }
}

fn retain_matching_arm_literals(yes: &mut [Stmt], no: &mut [Stmt], needed: Live) {
  let [.., Stmt::If(..), Stmt::Set(yes_to, yes_values)] = yes else {
    return;
  };
  let [.., Stmt::If(..), Stmt::Set(no_to, no_values)] = no else {
    return;
  };
  let ([Reg(slot)], [left @ (K(_) | Bool(_))], [right]) = (
    yes_to.as_slice(),
    yes_values.as_mut_slice(),
    no_values.as_mut_slice(),
  ) else {
    return;
  };
  if needed.contains(*slot) || yes_to != no_to || left != right {
    return;
  }
  // Each nested guard joins at its own literal initializer. Keep both
  // writes so the compiler reconstructs those jumps and local slots.
  for value in [left, right] {
    *value = RetainedInitializer(Box::new(std::mem::replace(value, Nil)));
  }
}

// A final operation can read one or more temporaries above the
// local receiving its result. Keep the read of that local before
// inlining the operands loses their original frame.
fn preserve_updated_local(preceding: &[Stmt], consumer: &mut Stmt, settings: &Simplification<'_>) {
  use super::assignments::single_store;
  let input = match consumer {
    Stmt::Return { values, .. } if values.len() == 1 => &mut values[0],
    Stmt::If(test, ..) => match &mut test.expr {
      Unary(UnaryOp::Not, input) => input.as_mut(),
      value => value,
    },
    _ => return,
  };
  let Reg(dst) = *input else { return };
  let Some((update, setup)) = preceding.split_last() else {
    return;
  };
  let Some((Reg(target), value)) = single_store(update) else {
    return;
  };
  if *target != dst {
    return;
  }
  let reads = value.reads();
  // A computation using both slots, such as a.x + b.y, can itself
  // have allocated the lower slot for its first operand.
  if reads.contains(dst) || !reads.contains(dst + 1) {
    return;
  }
  let Some(Stmt::Set(to, _)) = update_start(setup, dst) else {
    return;
  };
  if settings.optimization == OptimizationLevel::Roundtrip
    || to
      .range()
      .and_then(|span| settings.evaluation.frames.get(span.start))
      .is_some_and(|frame| usize::from(frame.top) > dst)
  {
    *input = RetainedLocal(dst);
  }
}

// Find the first temporary above an earlier write to dst. A conditional
// operand can allocate more slots, for example for arguments of a call
// in the key of t[a and f(b)]. It must leave dst alone on both paths.
fn update_start(setup: &[Stmt], dst: usize) -> Option<&Stmt> {
  use super::assignments::single_store;
  let temporary = |step: &Stmt| match single_store(step) {
    Some((Reg(r), operand)) if *r > dst && !operand.reads().contains(dst) => Some(*r),
    _ => None,
  };
  let mut first = None;
  for step in setup.iter().rev() {
    if let Some(r) = temporary(step) {
      first = (r == dst + 1).then_some(step);
    } else if let Stmt::If(test, yes, no) = step {
      if test.reads() != bit(dst + 1) || !yes.iter().chain(no).all(|s| temporary(s).is_some()) {
        return None;
      }
    } else {
      return first.filter(|_| matches!(single_store(step), Some((Reg(r), _)) if *r == dst));
    }
  }
  None
}

// A downward MOVE followed by TEST reads two separate locals when
// the next frame starts above the source. Keep both reads before
// reducing the guard to an assignment, where they would look like
// an ordinary short-circuit expression.
fn preserve_tested_copy(
  previous: Option<&mut Stmt>,
  test: &mut Condition,
  following: Option<&Stmt>,
  settings: &Simplification<'_>,
) {
  let (Some(Stmt::Set(to, from)), Some(next)) = (previous, following) else {
    return;
  };
  let ([Reg(dst)], [Reg(src) | RetainedLocal(src)]) = (to.as_slice(), from.as_slice()) else {
    return;
  };
  if dst >= src
    || !(super::operand_frame_base(next) == Some(src + 1)
      || next
        .local_initializer()
        .is_some_and(|slots| slots.iter().next() == Some(src + 1)))
  {
    return;
  }
  if settings.optimization != OptimizationLevel::Roundtrip
    && !to
      .range()
      .and_then(|span| settings.evaluation.frames.get(span.start))
      .is_some_and(|frame| frame.holds_temporary)
  {
    return;
  }
  let input = match &mut test.expr {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, input) => input.as_mut(),
    input => input,
  };
  if matches!(input, Reg(r) | RetainedLocal(r) if r == dst) {
    *input = RetainedLocal(*dst);
    from[0] = RetainedLocal(*src);
  }
}

// Substituting the lookup into a lazy field update would otherwise
// discard the register used to test the field before falling back.
fn retain_field_test_slot(choice: &mut Stmt, before: Option<&Stmt>, after: Option<&Stmt>) {
  use super::assignments::single_store;
  let (Some((Reg(dst), Field(..))), Some((Field(..), Reg(src)))) =
    (before.and_then(single_store), after.and_then(single_store))
  else {
    return;
  };
  let Stmt::Set(_, values) = choice else {
    return;
  };
  if let [Binary("and" | "or", left, _, base)] = values.as_mut_slice() {
    if dst == src && matches!(left.as_ref(), Reg(slot) if slot == dst) {
      *base = Some(*dst);
    }
  }
}
