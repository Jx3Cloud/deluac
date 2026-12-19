//! Express loop entry and exit tests after scope recovery.

use super::unused;
use crate::ir::{bindings_reach_repeat_test, has_free_break, Condition, Expr, LocalScopeEnd, Stmt};
use crate::render::fits_expression;

// The body has no entry work before a leading break test. Its other
// arm can become the body only when it already runs to the loop latch.
fn header_tests(header: &mut Condition, body: &mut Vec<Stmt>) {
  let mut consumed = 0;
  while let Some(Stmt::If(test, yes, no)) = body.get(consumed) {
    let (keep, rest) = match (yes.as_slice(), no.as_slice()) {
      ([Stmt::Break], rest) => (false, rest),
      (rest, [Stmt::Break]) => (true, rest),
      _ => break,
    };
    if !rest.is_empty() && consumed + 1 != body.len() {
      break;
    }
    let test = if keep {
      test.clone()
    } else {
      test.clone().map_expr(Expr::inverted_test)
    };
    let next = if matches!(header.expr, Expr::Bool(true)) {
      test
    } else {
      header.clone().and(test)
    };
    if !fits_expression(&next) {
      break;
    }
    *header = next;
    if !rest.is_empty() {
      let Some(Stmt::If(_, yes, no)) = body.pop() else {
        unreachable!()
      };
      *body = if keep { yes } else { no };
      return;
    }
    consumed += 1;
  }
  body.drain(..consumed);
}

// An until test still sees the iteration's declarations. Follow only
// the scopes that also enclose the original break test. Do not extend a
// sibling scope that ended immediately before the test.
fn take_exit(body: &mut Vec<Stmt>, base: usize) -> Option<(Condition, usize)> {
  if let Some(Stmt::Locals(slots, inner, LocalScopeEnd::Shared | LocalScopeEnd::Inferred)) =
    body.last_mut()
  {
    let next = slots.iter().last().map_or(base, |slot| base.max(slot + 1));
    return take_exit(inner, next);
  }
  let (last, prefix) = body.split_last()?;
  if let Some(Stmt::Locals(slots, _, end)) = prefix.last() {
    if bindings_reach_repeat_test(*slots, end, base) {
      return None;
    }
  }
  let Stmt::If(_, yes, no) = last else {
    return None;
  };
  if !matches!(yes.as_slice(), [Stmt::Break]) || !no.is_empty() {
    return None;
  }
  let Some(Stmt::If(test, ..)) = body.pop() else {
    unreachable!()
  };
  Some((test, base))
}

// On a normal back edge the header runs immediately after the last
// statement. If that statement only breaks when the next test fails,
// the header already makes the decision using the updated bindings.
fn redundant_exit(header: &Condition, body: &[Stmt], options: super::ReadableChoices<'_>) -> bool {
  let Some(Stmt::If(exit, yes, no)) = body.last() else {
    return false;
  };
  if !matches!(yes.as_slice(), [Stmt::Break])
    || !no.is_empty()
    // A separate break jump can be part of the header's layout.
    // We keep the header and only discard the exit in the body.
    || !super::guards::direct_operand(header)
    || !super::guards::direct(exit)
    || header.reads() & options.observable != crate::registers::Registers::EMPTY
  {
    return false;
  }
  let mut prefix = &header.expr;
  loop {
    if crate::simplify::predicates::test_relation(prefix, exit, &options.function.constants)
      == Some(false)
    {
      return true;
    }
    // If the first term fails, no other term can run.
    let Expr::Binary("and", left, _, None) = prefix else {
      return false;
    };
    prefix = left;
  }
}

pub(super) fn constant_repeat(stmt: &mut Stmt) {
  let Stmt::Repeat(body, test, None, _) = stmt else {
    return;
  };
  if !matches!(test.expr, Expr::Bool(_) | Expr::Nil)
    || test.observed_result()
    || test.retains_write()
    || test.jump_literal()
    || super::guards::transfer(body)
  {
    return;
  }
  if matches!(test.expr, Expr::Bool(true)) {
    // Keep the iteration scope even when a guard takes over its exits.
    if super::transfers::one_pass(body) {
      *stmt = unused::unconditional(std::mem::take(body), super::BlockEnd::BeforeLoopTest);
    }
  } else {
    // An unconditional back edge lets leading guards become the header.
    *stmt = Stmt::While(
      Vec::new(),
      Condition::synthetic(Expr::Bool(true)),
      std::mem::take(body),
      None,
    );
  }
}

pub(super) fn simplify(stmt: &mut Stmt, options: super::ReadableChoices<'_>) {
  constant_repeat(stmt);
  let Stmt::While(setup, header, body, None) = stmt else {
    return;
  };
  if unused::has_label(body) {
    return;
  }
  if !setup.is_empty() {
    // With no work after the test the setup is one full iteration.
    // The condition keeps its original enclosing bindings.
    if body.is_empty() && !unused::has_label(setup) {
      let condition = std::mem::replace(header, Condition::synthetic(Expr::Nil));
      *stmt = Stmt::Repeat(
        std::mem::take(setup),
        condition.map_expr(Expr::inverted_test),
        None,
        None,
      );
    }
    return;
  }
  header_tests(header, body);
  if redundant_exit(header, body, options) {
    body.pop();
  }
  if matches!(header.expr, Expr::Bool(true)) {
    if let Some((exit, base)) = take_exit(body, 0) {
      *stmt = Stmt::Repeat(std::mem::take(body), exit, None, Some(base));
      return;
    }
  }
  if unused::outcome(header) == Some(false) && !header.retains_frame() {
    *stmt = unused::discard(header);
    return;
  }
  // A final exit makes the first iteration the only possible one.
  // A prior break would change targets if the loop were removed.
  match body.as_slice() {
    [prefix @ .., Stmt::Break] if !has_free_break(prefix) => {
      body.pop();
    }
    [prefix @ .., Stmt::Return { .. }] if !has_free_break(prefix) => {}
    _ => return,
  }
  *stmt = Stmt::If(
    std::mem::replace(header, Condition::synthetic(Expr::Nil)),
    std::mem::take(body),
    vec![],
  );
}
