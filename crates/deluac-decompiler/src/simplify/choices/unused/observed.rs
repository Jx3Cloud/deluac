//! Preserve writes that can be seen from a later lookup, even when
//! the branch itself has no work left.
use super::super::{assignment, observed_operand, ReadableChoices};
use super::{discardable, effects, guarded, has_label, operand, outcome};
use crate::ir::{Condition, Expr, Stmt};
use crate::registers::Registers;
use crate::simplify::predicates::reaches_top;
use Expr::*;

pub(super) fn discard(test: &Condition) -> Stmt {
  // Carry the write through guard merging. A bypass of this test
  // must also bypass the assignment to the discarded result.
  if test.retains_negation() || test.compared_value().is_some() {
    return Stmt::If(test.clone(), vec![], vec![]);
  }
  if let Binary(op, first, last, _) = &test.expr {
    if test.retains_write()
      && matches!(**last, Reg(_) | RetainedLocal(_))
      && matches!(**first, Binary("and" | "or", ..))
      && outcome(first) == Some(*op == "or")
    {
      return discard(&test.clone().map_expr(|_| first.as_ref().clone()));
    }
    if matches!(**last, Bool(false)) {
      // The Lua 5.1 jump spelling of "and false" does not write a
      // boolean. Only the prefix can have left a result for the next arm.
      if *op == "and" && test.jump_literal() {
        return Stmt::If(
          test.clone().map_expr(|_| operand(first).clone()),
          vec![],
          vec![],
        );
      }
      // A false fallback can clear an earlier value on a path which
      // skipped a call. Keep the short circuit that controls it.
      if *op == "or" && test.retains_write() {
        return Stmt::If(test.clone(), vec![], vec![]);
      }
      if *op == "and" {
        // Every truthy result is overwritten. A direct statement
        // call already discards its result.
        if matches!(&**first, Call(callee,..) if callee.inert()) {
          if let Some(stmt) = effects(first) {
            return stmt;
          }
        }
        return Stmt::If(test.clone(), vec![], vec![]);
      }
    }
  }
  // Do not store a false or nil prefix in the result slot when
  // the original condition skipped the call and its write.
  if let Binary(op @ ("and" | "or"), left, right, _) = operand(test) {
    if operand(left).inert() && !discardable(right) && outcome(test).is_none() {
      let action = discard(&test.clone().map_expr(|_| *right.clone()));
      return guarded(op, left, action);
    }
  }
  Stmt::If(
    test.clone().map_expr(|expr| operand(&expr).clone()),
    vec![],
    vec![],
  )
}

// A direct statement call already reused its result slot for a
// stable local. Clearing the slot again cannot release a reference.
pub(in crate::simplify::choices) fn remove_call_clears(
  body: &mut Vec<Stmt>,
  options: ReadableChoices<'_>,
) {
  body.dedup_by(|after, before| {
    let (
      Stmt::If(test, yes, no),
      Stmt::Call {
        expression: Call(callee, _, base),
        ..
      },
    ) = (after, before)
    else {
      return false;
    };
    yes.is_empty()
      && no.is_empty()
      && matches!(test.expr, Bool(_) | Nil)
      && test.temporary_base() == Some(*base)
      && !test.retains_frame()
      && matches!(**callee, Reg(r) | RetainedLocal(r) if !options.observable.contains(r))
  });
}

// Recover the part of a branch hidden behind a literal jump. A pure
// constant inferred from an enclosing test had no such jump of its own.
fn skipped_arm<'a>(test: &Condition, yes: &'a [Stmt], no: &'a [Stmt]) -> &'a [Stmt] {
  match (outcome(test), yes) {
    (Some(_), _)
      if matches!(test.expr, Bool(_) | Nil)
        && test.setup().is_some()
        && test.prepared_inputs() == Registers::EMPTY
        && !test.retains_write() =>
    {
      &[]
    }
    (Some(true), _) => no,
    (Some(false), _) => yes,
    (None, [Stmt::If(inner, body, dead)])
      if matches!(inner.expr, Bool(true)) && body.is_empty() =>
    {
      dead
    }
    _ => &[],
  }
}

pub(in crate::simplify::choices) fn reserves_top(arm: &[Stmt], top: usize) -> bool {
  let reaches = |expr: &Expr| reaches_top(expr, top);
  let test_reaches =
    |test: &Condition| reaches(test) || test.temporary_base() == top.checked_sub(1);
  Stmt::any_in(arm, |s| match s {
    Stmt::Call { expression, .. } => reaches(expression),
    Stmt::Locals(slots, _, crate::ir::LocalScopeEnd::BeforeReuse) => {
      slots.contains(top.saturating_sub(1))
    }
    Stmt::If(test, ..) => test_reaches(test),
    Stmt::ElseIf(arms, _) => arms.iter().any(|(test, _)| test_reaches(test)),
    Stmt::Return { site, values } => {
      site.as_ref().is_some_and(|site| {
        site.reserved.contains(top.saturating_sub(1))
          || !values.is_empty() && site.base + values.len() >= top
      }) || values.iter().any(reaches)
    }
    Stmt::Set(_, values) => values.iter().any(reaches),
    _ => false,
  })
}

// A direct comparison does not write a result. Compiling it as a
// local can release a reference before the next callback. Conversely,
// shrinking the frame can expose a temporary left by an earlier call.
fn keep_layout(test: &Condition, yes: &[Stmt], no: &[Stmt], options: ReadableChoices<'_>) -> bool {
  let top = usize::from(options.function.signature.stack);
  // Turning a short-circuit test into a discarded value emits a
  // TESTSET on its bypass path. Keep the conditional write even
  // when a shared action separates this test from the next lookup.
  if matches!(&test.expr, Binary("and" | "or", first, last, _) if first.inert() && !discardable(last))
    && test.temporary_base().is_some()
    && test.test_positions().any(|pc| {
      options
        .evaluation
        .frames
        .get(pc)
        .is_some_and(|f| f.holds_temporary && f.reaches_callback)
    })
  {
    return true;
  }
  // Capturing a direct comparison in a new local can also grow
  // the frame a preceding lookup already observed.
  if test.can_use_arm_frame()
    && !discardable(test)
    && test.reads().contains(top.saturating_sub(1))
    && test
      .last_test()
      .and_then(|pc| options.evaluation.frames.get(pc))
      .is_some_and(|frame| frame.observed)
  {
    return true;
  }
  let Some(frame) = options.choice_frame else {
    return false;
  };
  // The write itself can reserve the last slot. Lua 5.1.2 can
  // compile a literal test to a bare jump, so keep its discarded
  // value alone when the skipped arm needs no space above it.
  if test.retains_write()
    && matches!(test.expr, Nil | Bool(_))
    && !reserves_top(skipped_arm(test, yes, no), top)
  {
    return false;
  }
  // An unreachable test can reserve the top slot too. Simplifying
  // a double negation removes the NOT that wrote it, even when
  // both branches of the test remain in the output.
  if (outcome(test).is_some() || frame.skipped_reservation().is_some())
    && test.temporary_base() == top.checked_sub(1)
    && test
      .last_test()
      .is_some_and(|end| frame.last_reservation == end.checked_sub(1))
  {
    return true;
  }
  if test.jump_literal()
    && test
      .last_test()
      .is_some_and(|test| frame.last_reservation.is_none_or(|last| last <= test))
    && reserves_top(skipped_arm(test, yes, no), top)
  {
    return true;
  }
  let direct = test.can_use_arm_frame()
    && !discardable(test)
    && test.last_test().is_some_and(|pc| pc < frame.last_observer);
  let exposed = test.setup().is_none()
    || test.test_positions().any(|pc| {
      options
        .evaluation
        .frames
        .get(pc)
        .is_none_or(|frame| usize::from(frame.top) >= top)
    });
  // Bare jumps have no reachable instructions in the skipped arm.
  // For a loaded literal the graph retains both paths. A reservation
  // after the false edge still sets the stack height without this arm.
  let reserves = if test.setup().is_none() || test.jump_literal() || outcome(test).is_none() {
    false
  } else if outcome(test) == Some(false) {
    // A later, unreachable call may use the same top slot but can
    // disappear as well. Only a reachable use can replace this one.
    test
      .jump_target(&options.function.code)
      .zip(frame.last_reachable_reservation)
      .is_none_or(|(target, last)| last < target)
  } else {
    true
  };
  direct
    || (frame.skipped_reservation().is_some() || reserves && exposed)
      && !test.prepared_inputs().contains(top.saturating_sub(1))
      && !reaches_top(test, top)
      && reserves_top(skipped_arm(test, yes, no), top)
}

// In a constant branch the compiler can omit the whole test. The
// resulting return followed by a jump still has an alternative arm.
// Keep that arm if it alone reserves space visible to a callback.
pub(in crate::simplify::choices) fn rejoin_returns(
  body: &mut Vec<Stmt>,
  options: ReadableChoices<'_>,
) {
  let Some(peak) = options.choice_frame.and_then(|f| f.skipped_reservation()) else {
    return;
  };
  for i in 1..body.len() {
    let (before, next) = body.split_at_mut(i);
    // The taken arm may be a skipped test. Once the alternative
    // returns, only the skipped path can reach the other return.
    if let (
      Stmt::If(test, yes, no),
      Stmt::Return {
        site: Some(other), ..
      },
    ) = (&mut before[i - 1], &next[0])
    {
      if other.range().contains(&peak)
        && outcome(test) == Some(false)
        && matches!(no.last(), Some(Stmt::Return { .. }))
        && !has_label(yes)
      {
        test.retain_arms();
        yes.push(std::mem::replace(&mut next[0], Stmt::Empty));
        body.remove(i);
        return;
      }
    }
    let (
      Stmt::Return {
        site: Some(first), ..
      },
      Stmt::If(test, yes, no),
    ) = (&before[i - 1], &mut next[0])
    else {
      continue;
    };
    if !matches!(test.expr, Bool(true)) || test.setup().is_some() || !yes.is_empty() {
      continue;
    }
    let Some(Stmt::Return {
      site: Some(other), ..
    }) = no.last()
    else {
      continue;
    };
    if first.range().end < peak && peak < other.range().end && !has_label(no) {
      test.retain_frame();
      yes.push(std::mem::replace(&mut before[i - 1], Stmt::Empty));
      body.remove(i - 1);
      return;
    }
  }
}

// A pure test can still be the only writer of the highest slot. If
// both arms return the same value or a predicate is known, dropping
// the choice can also remove workspace from a skipped return.
fn keep_arms(test: &Condition, yes: &[Stmt], no: &[Stmt], options: ReadableChoices<'_>) -> bool {
  let Some(top) = options.stack_limit() else {
    return false;
  };
  if test.retains_write()
    || !test.test_positions().any(|pc| {
      options.evaluation.frames.get(pc).is_some_and(|f| {
        f.holds_temporary
          && (f.observed
            || options
              .choice_frame
              .is_some_and(|frame| frame.last_observer > pc))
      })
    })
  {
    return false;
  }
  let at_top = test.temporary_base() == top.checked_sub(1);
  // Even a redundant trailing literal can have used the only slot
  // above the condition's first operand.
  let literal = matches!(&test.expr, Binary("and" | "or", _, last, _)
    if matches!(last.as_ref(), Bool(_) | Nil | K(_)))
    && test.last_test().is_some_and(|pc| {
      options
        .choice_frame
        .is_some_and(|frame| frame.last_reservation == pc.checked_sub(1))
    });
  if at_top && (outcome(test).is_some() || literal) {
    return true;
  }
  // A redundant literal can hide a tautology such as x or not x.
  // If that makes a return unreachable, its argument slots must
  // still be reserved for lookups earlier in the condition.
  if let Binary(op @ ("and" | "or"), prefix, last, _) = &test.expr {
    let pass = *op == "and";
    if outcome(last) == Some(pass)
      && reserves_top(if pass { yes } else { no }, top)
      && crate::simplify::predicates::fixed_truth(prefix, &options.function.constants)
        == Some(!pass)
    {
      return true;
    }
  }
  if !discardable(test) {
    return false;
  }
  if at_top && (super::same_return(yes, no) || matches!(operand(test), Varargs)) {
    return true;
  }
  (at_top || reserves_top(yes, top) || reserves_top(no, top))
    && crate::simplify::predicates::fixed_truth(test, &options.function.constants).is_some()
}

pub(in crate::simplify::choices) fn protects_nested(
  test: &Condition,
  yes: &[Stmt],
  no: &[Stmt],
  options: ReadableChoices<'_>,
) -> bool {
  keep_arms(test, yes, no, options) || keep_layout(test, yes, no, options)
}

// A final literal can reuse the first test's temporary. Declaring
// it before the condition would grow the frame. Limit its binding
// to the arm where the write occurs, after its last possible read.
fn localize_test_write(test: &mut Condition, arm: &mut Vec<Stmt>) {
  let [Stmt::Set(to, values), Stmt::If(last, body, rest)] = arm.as_slice() else {
    return;
  };
  let ([Reg(dst)], [Bool(_) | Nil | K(_)]) = (to.as_slice(), values.as_slice()) else {
    return;
  };
  if !body.is_empty()
    || !rest.is_empty()
    || last.explicit_skip().is_some()
    || !matches!(last.tested_value(), Reg(r) if r == dst)
    || !last.prepared_inputs().contains(*dst)
    || test.temporary_base() != Some(*dst)
  {
    return;
  }
  let slot = crate::registers::slot(*dst);
  let init = arm.remove(0);
  *arm = vec![Stmt::locals(slot, vec![init])];
  // The first vararg already overwrote the same slot on the
  // false path. No reference survives in a false or nil value.
  if matches!(&test.expr, Binary("or", first, last, _) if matches!(**first, Varargs)
    && matches!(**last, Nil | Bool(false)))
  {
    test.expr = Varargs;
  }
}

// Collapse consecutive skips without moving a possible callback
// into a slot left by the tested call.
pub(in crate::simplify::choices) fn preserve_frame(stmt: &mut Stmt, options: ReadableChoices<'_>) {
  use crate::ir::{binary, negate};
  if let Stmt::If(test, yes, no) = stmt {
    // A placeholder for a declaration can turn into an assignment
    // after the earlier choice folding pass has already seen the test.
    // A retained literal only needs the write and its reachable
    // action. Discarding its result preserves the original slot.
    let keep_operand = !(test.retains_write() && matches!(test.expr, Nil | Bool(_)))
      && assignment(yes).is_some_and(|(dst, _)| {
        assignment(no).is_some_and(|(r, _)| r == dst)
          && observed_operand(test, dst, options.evaluation.frames)
      });
    // A direct lookup or call writes a single temporary on every
    // path. A scoped discard can preserve it ahead of a shared write.
    if keep_operand
      && yes == no
      && matches!(test.expr, Call(..) | Method(..) | Field(..) | Global(..))
    {
      test.retain_frame();
    } else if keep_operand || keep_arms(test, yes, no, options) {
      test.retain_arms();
      localize_test_write(test, yes);
      localize_test_write(test, no);
    } else if keep_layout(test, yes, no, options) {
      test.retain_frame();
    }
    // Restore the skipped operand in `x and false and f()` without
    // emitting an empty true arm.
    if matches!(test.expr, Bool(true)) && yes.is_empty() {
      if let [Stmt::If(last, arm, tail)] = no.as_mut_slice() {
        if tail.is_empty()
          && !has_label(arm)
          && options
            .stack_limit()
            .is_some_and(|top| reaches_top(last, top))
        {
          *test = last.clone().map_expr(|e| binary("and", Bool(false), e));
          *yes = std::mem::take(arm);
          no.clear();
        }
      }
    }
  }
  match stmt {
    Stmt::If(test, yes, no) if test.retains_frame() && no.is_empty() => {
      let mut skipped = false;
      while let [Stmt::If(inner, body, dead)] = yes.as_mut_slice() {
        if !body.is_empty()
          || inner.explicit_skip().is_some()
          || !matches!(inner.expr, Bool(true))
          || dead.is_empty()
          || has_label(dead)
        {
          break;
        }
        *yes = std::mem::take(dead);
        skipped = true;
      }
      if skipped {
        // A literal true skips the arm without a LOADBOOL. Testing a
        // literal false on newer compilers can overwrite the result.
        test.expr = binary(
          "or",
          negate(std::mem::replace(&mut test.expr, Nil)),
          Bool(true),
        );
        std::mem::swap(yes, no);
      }
    }
    Stmt::While(setup, test, body, None)
      if test.retains_frame()
        && setup.is_empty()
        && matches!(body.as_slice(), [Stmt::Break, _, ..])
        && !has_label(body) =>
    {
      test.expr = binary("and", std::mem::replace(&mut test.expr, Nil), Bool(false));
      body.remove(0);
    }
    _ => {}
  }
  // A short-circuit test can have a separate literal as its final
  // operand. Keep that conditional write before pruning empty arms.
  if let Stmt::If(test, yes, no) = stmt {
    if let [Stmt::If(last, body, rest)] = yes.as_slice() {
      if test.observed_result()
        && test.explicit_skip().is_none()
        && last.explicit_skip().is_none()
        && last.retains_write()
        && no.is_empty()
        && body.is_empty()
        && rest.is_empty()
      {
        // A false or nil result already cleared this slot. When
        // the fallback only overwrites the same slot with a scalar,
        // keep the lookup or call and its one result on both paths.
        let cleared = matches!(&test.expr, Unary(crate::ir::UnaryOp::Not, value)
          if matches!(**value, Call(..) | Method(..) | Field(..)))
          && matches!(last.tested_value(), Bool(_) | Nil | K(_))
          && last.temporary_base().is_some()
          && test.temporary_base() == last.temporary_base()
          && !last.retains_frame()
          && !test.retains_frame();
        if !cleared {
          *test = test.clone().and(last.clone());
        }
        yes.clear();
      }
    }
  }
}
