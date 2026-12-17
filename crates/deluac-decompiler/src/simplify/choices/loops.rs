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

// Only one edge can be replaced by an if. A second goto still
// needs the label, and a label inside the suffix could lose its caller.
fn guard_remainder(body: &mut Vec<Stmt>, label: &mut Option<usize>) {
  let Some(target) = *label else { return };
  let mut incoming = 0;
  Stmt::visit(body, |s| {
    if matches!(s, Stmt::Goto { label, .. } if *label == target) {
      incoming += 1;
    }
  });
  if incoming == 0 || incoming == 1 && !unused::has_label(body) && guard_suffix(body, target) {
    *label = None;
  }
}

// Keep preceding declarations in their original scope. An empty
// CLOSE at the label already belongs to the iterator's lexical exit.
fn guard_suffix(body: &mut Vec<Stmt>, target: usize) -> bool {
  let end = body.iter().rposition(|s|
    !matches!(s, Stmt::Close { pc, slots, .. } if *pc >= target && *slots == crate::registers::Registers::EMPTY)
  ).map_or(0, |i| i+1);
  let Some(index) = body[..end].iter().position(|s| {
    let Stmt::If(test, yes, no) = s else {
      return false;
    };
    no.is_empty()
      && (yes.len() > 1
        || !(test.retains_write() || test.retains_frame() || test.retains_negation()))
      && matches!(yes.last(),
      Some(Stmt::Goto { label, site, .. }) if *label == target && site.scope.is_none())
  }) else {
    return match body[..end].last_mut() {
      Some(Stmt::Locals(_, nested, LocalScopeEnd::Shared | LocalScopeEnd::Inferred)) => {
        guard_suffix(nested, target)
      }
      _ => false,
    };
  };
  if index + 1 == end
    || body[index + 1..end]
      .iter()
      .any(|s| matches!(s, Stmt::Close { .. }))
  {
    return false;
  }
  let tail = body.drain(index + 1..end).collect();
  let Stmt::If(test, yes, no) = &mut body[index] else {
    unreachable!()
  };
  yes.pop();
  test.use_lexical_else();
  if yes.is_empty() {
    test.expr = std::mem::replace(&mut test.expr, Expr::Nil).inverted_test();
    *yes = tail;
  } else {
    *no = tail;
  }
  true
}

pub(super) fn simplify(stmt: &mut Stmt) {
  if let Stmt::For(_, _, body, scope) | Stmt::Each(_, _, _, body, scope) = stmt {
    guard_remainder(body, &mut scope.label);
    return;
  }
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
