//! Express loop entry and exit tests after scope recovery.

use super::unused;
use crate::ir::{has_free_break, Condition, Expr, Stmt};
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

pub(super) fn simplify(stmt: &mut Stmt) {
  let Stmt::While(setup, header, body, None) = stmt else {
    return;
  };
  // A setup runs before every test. Keep its order and the lifetime of
  // any bindings it introduces. A label may bypass a leading guard.
  if !setup.is_empty() || unused::has_label(body) {
    return;
  }
  header_tests(header, body);
  if unused::outcome(header) == Some(false) {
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
