//! Keep any effects of evaluating a condition whose result is unused.

use super::BlockEnd;
use crate::ir::{Condition, Expr, LocalScopeEnd, Stmt, UnaryOp};
use crate::registers::Registers;
use Expr::*;

mod observed;
pub(super) use observed::{
  preserve_frame, protects_nested, rejoin_returns, remove_call_clears, reserves_top,
};

fn operand(test: &Expr) -> &Expr {
  match test {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, value) | SingleResult(value) => operand(value),
    Binary("==" | "~=", ..) => test.comparison_operand().map_or(test, operand),
    // A direct negated local only reverses a jump. An actual NOT
    // instruction can overwrite the temporary left by the prefix.
    Binary("and" | "or", a, b, _)
      if b.inert()
        || matches!(&**b, Unary(UnaryOp::Not, inner) if matches!(**inner, Reg(_) | RetainedLocal(_))) =>
    {
      operand(a)
    }
    _ => test,
  }
}

pub(in crate::simplify) fn discardable(test: &Expr) -> bool {
  let test = operand(test);
  match test {
    Binary("and" | "or", a, b, _) => discardable(a) && discardable(b),
    _ => test.inert() || matches!(test, Varargs),
  }
}

fn guarded(op: &str, left: &Expr, action: Stmt) -> Stmt {
  let guard = if op == "and" {
    left.clone()
  } else {
    left.clone().inverted_test()
  };
  Stmt::If(Condition::synthetic(guard), vec![action], vec![])
}

// An index, global lookup, arithmetic operation, or comparison may raise
// or run user code. The renderer can evaluate such a test in a short
// scope. A call can be emitted directly, with its results discarded.
pub(crate) fn effects(test: &Expr) -> Option<Stmt> {
  let test = operand(test);
  match test {
    Call(.., base) | Method(.., base) => Some(Stmt::Call {
      base: *base,
      expression: test.clone(),
    }),
    Binary(op @ ("and" | "or"), left, right, _) => match effects(right)? {
      Stmt::Empty => effects(left),
      action => Some(guarded(op, left, action)),
    },
    _ if discardable(test) => Some(Stmt::Empty),
    _ => None,
  }
}

pub(super) fn discard(test: &Condition) -> Stmt {
  // A constant prefix can make every observed producer unreachable.
  if test.retains_write() && !test.observed_result() && test.comparison_operand().is_none() {
    // The producer is still a separate local. Evaluating the empty
    // test as a discarded expression would write the next slot.
    if matches!(test.tested_value(), Reg(_) | RetainedLocal(_)) {
      return Stmt::Empty;
    }
    return Stmt::If(test.clone(), vec![], vec![]);
  }
  if test.retains_write() || test.observed_result() && !discardable(test) {
    return observed::discard(test);
  }
  effects(test)
    .unwrap_or_else(|| Stmt::If(Condition::synthetic(operand(test).clone()), vec![], vec![]))
}

// A lexical CLOSE still guides scope recovery. Once declarations
// and labels have been placed, an arm with no cell updates and no
// statements inside the scope has no executable work.
fn empty_arm(body: &[Stmt]) -> bool {
  body.iter().all(|s| {
    matches!(
      s,
      Stmt::Empty
        | Stmt::Close {
          slots: Registers::EMPTY,
          ..
        }
    )
  })
}

fn guard(test: Condition, rest: Vec<Stmt>) -> Stmt {
  if rest.is_empty() {
    return discard(&test);
  }
  Stmt::If(test.map_expr(Expr::inverted_test), rest, vec![])
}

// A known result does not imply a pure test. In `f() and false` the
// call still runs. Retain its effects before entering the selected arm.
pub(in crate::simplify) fn outcome(test: &Expr) -> Option<bool> {
  match test {
    Bool(value) => Some(*value),
    Nil => Some(false),
    Unary(UnaryOp::Not, value) => Some(!outcome(value)?),
    Binary(op @ ("and" | "or"), left, right, _) => {
      let stop = *op == "or";
      (outcome(right) == Some(stop) || outcome(left) == Some(stop)).then_some(stop)
    }
    _ => None,
  }
}

pub(super) fn keeps_skipped_arm(test: &Condition) -> bool {
  test.retains_frame() && outcome(test).is_some() || test.retains_arms()
}

pub(super) fn has_label(body: &[Stmt]) -> bool {
  Stmt::any_in(body, |s| {
    matches!(
      s,
      Stmt::Label(_) | Stmt::Locals(_, _, LocalScopeEnd::Label(_))
    )
  })
}

// Keep the scope of any declarations. A direct exit can use the
// enclosing block's return handling unless a loop test follows it.
pub(super) fn unconditional(mut body: Vec<Stmt>, end: BlockEnd) -> Stmt {
  match body.as_slice() {
    [] => Stmt::Empty,
    [Stmt::Break | Stmt::Return { .. }] if end != BlockEnd::BeforeLoopTest => body.pop().unwrap(),
    [Stmt::Locals(..)] => body.pop().unwrap(),
    [_] if super::guards::can_move(&body, false) => body.pop().unwrap(),
    _ => Stmt::Locals(Registers::EMPTY, body, LocalScopeEnd::Explicit),
  }
}

fn select_arm(
  test: &Condition,
  yes: &mut Vec<Stmt>,
  no: &mut Vec<Stmt>,
  end: BlockEnd,
) -> Option<Stmt> {
  let taken = outcome(test)?;
  if has_label(yes) || has_label(no) {
    return None;
  }
  let mut arm = std::mem::take(if taken { yes } else { no });
  let action = discard(test);
  if !matches!(action, Stmt::Empty) {
    arm.insert(0, action);
  }
  Some(unconditional(arm, end))
}

type Arm = (Condition, Vec<Stmt>);

fn chain(mut arms: Vec<Arm>, tail: Vec<Stmt>) -> Stmt {
  if arms.len() == 1 {
    let (test, yes) = arms.pop().unwrap();
    Stmt::If(test, yes, tail)
  } else {
    Stmt::ElseIf(arms, tail)
  }
}

// A blank clause suppresses every later clause on a successful test.
// Work backwards so each such test guards just the remaining suffix.
// Keep long dispatchers flat instead of introducing unbounded nesting.
fn guard_suffix(mut arms: Vec<Arm>, mut rest: Vec<Stmt>) -> Stmt {
  while let Some(i) = arms
    .iter()
    .rposition(|(test, yes)| !keeps_skipped_arm(test) && empty_arm(yes))
  {
    let later = arms.split_off(i + 1);
    if !later.is_empty() {
      rest = vec![chain(later, rest)];
    }
    let (test, _) = arms.pop().unwrap();
    let action = guard(test, rest);
    if arms.is_empty() {
      return action;
    }
    rest = match action {
      Stmt::Empty => vec![],
      stmt => vec![stmt],
    };
  }
  chain(arms, rest)
}

// The right operand of `a or (f() and false)` must run exactly
// when the false arm runs. Keep the evaluation on that path and
// let the branch test just `a`. The dual case uses the true arm.
fn split_effect(test: &mut Condition, yes: &mut Vec<Stmt>, no: &mut Vec<Stmt>) {
  if test.retains_write() || test.retains_frame() {
    return;
  }
  let Binary(op @ ("and" | "or"), left, right, _) = &mut test.expr else {
    return;
  };
  let taken = *op == "and";
  if outcome(right) != Some(taken) || outcome(left).is_some() {
    return;
  }
  // Discard the suffix with the test's original storage constraints.
  let head = std::mem::replace(&mut **left, Nil);
  test.expr = std::mem::replace(&mut **right, Nil);
  let effect = discard(test);
  test.expr = head;
  if !matches!(effect, Stmt::Empty) {
    let arm = if taken { yes } else { no };
    arm.insert(0, effect);
  }
}

// An elseif chain may already be flat when a constant test is
// recovered. Preserve the same skipped stack reservations as an if.
pub(super) fn preserve_alternatives(arms: &mut [Arm], tail: &[Stmt], top: usize) {
  if !arms
    .iter()
    .any(|(test, _)| matches!(test.expr, Bool(_) | Nil))
  {
    return;
  }
  let mut reserved = reserves_top(tail, top);
  for (test, arm) in arms.iter_mut().rev() {
    let here = reserves_top(arm, top);
    if matches!(test.expr, Bool(true)) && reserved || matches!(test.expr, Bool(false) | Nil) && here
    {
      test.retain_arms();
    }
    reserved |= here || test.temporary_base() == top.checked_sub(1);
  }
}

pub(super) fn remove_empty_branches(body: &mut Vec<Stmt>, end: BlockEnd) {
  body.retain_mut(|stmt| {
    match stmt {
      Stmt::If(test, yes, no) => {
        test.use_lexical_else();
        if empty_arm(no) {
          no.clear();
        }
        if keeps_skipped_arm(test) {
          // A literal true with no alternative emits no test and
          // skips no stack reservation. Keep explicit writes and
          // exits whose continuation still contributes to the frame.
          if !matches!(test.expr, Bool(true))
            || !no.is_empty()
            || test.retains_arms()
            || test.retains_write()
            || test.jump_literal()
            || Stmt::any_in(yes, |s| {
              matches!(s, Stmt::Return { .. } | Stmt::Break | Stmt::Goto { .. })
            })
          {
            return true;
          }
        }
        split_effect(test, yes, no);
        if let Some(selected) = select_arm(test, yes, no, end) {
          *stmt = selected;
        } else if empty_arm(yes) {
          let test = std::mem::replace(test, Condition::synthetic(Nil));
          *stmt = guard(test, std::mem::take(no));
        }
      }
      Stmt::ElseIf(arms, tail) => {
        arms.retain(|(test, body)| {
          !matches!(test.expr, Bool(false) | Nil) || keeps_skipped_arm(test) || has_label(body)
        });
        if let Some(index) = arms
          .iter()
          .position(|(test, _)| matches!(test.expr, Bool(true)) && !keeps_skipped_arm(test))
        {
          if !has_label(tail) && arms[index..].iter().all(|(_, body)| !has_label(body)) {
            *tail = std::mem::take(&mut arms[index].1);
            arms.truncate(index);
          }
        }
        for (test, _) in &mut *arms {
          test.use_lexical_else();
        }
        if empty_arm(tail) {
          tail.clear();
        }
        // Consecutive exclusions have the same successor. Group
        // only as many as can safely fit in one expression.
        arms.dedup_by(|(right, b), (left, a)| {
          empty_arm(a) && empty_arm(b) && super::guards::merge_tests(left, right)
        });
        let blanks = arms.iter().filter(|(_, yes)| empty_arm(yes)).count();
        if arms.is_empty() {
          *stmt = unconditional(std::mem::take(tail), end);
        } else if arms.len() == 1
          || blanks != 0 && blanks <= crate::structure::short_circuit::MAX_GUARD_TERMS
        {
          *stmt = guard_suffix(std::mem::take(arms), std::mem::take(tail));
        }
      }
      _ => {}
    }
    !matches!(stmt, Stmt::Empty)
  });
  // A discarded guard and its surviving arm can share the enclosing
  // scope when neither introduces a local or an exit.
  let inline = |stmt: &Stmt| match stmt {
    Stmt::Locals(Registers::EMPTY, arm, LocalScopeEnd::Explicit) => {
      super::guards::can_move(arm, false)
    }
    _ => false,
  };
  if body.iter().any(inline) {
    let capacity = body.len();
    let previous = std::mem::replace(body, Vec::with_capacity(capacity));
    for stmt in previous {
      let flatten = inline(&stmt);
      match stmt {
        Stmt::Locals(_, arm, _) if flatten => body.extend(arm),
        _ => body.push(stmt),
      }
    }
  }
}

fn same_return(yes: &[Stmt], no: &[Stmt]) -> bool {
  let ([Stmt::Return { values: a, .. }], [Stmt::Return { values: b, .. }]) = (yes, no) else {
    return false;
  };
  // Retention records where a local was evaluated. Both forms
  // return exactly the same value from the same binding.
  a == b
    || matches!((a.as_slice(), b.as_slice()),
    ([Reg(r) | RetainedLocal(r)], [Reg(s) | RetainedLocal(s)]) if r == s)
}

// Reuse the original return, including its result count. In an elseif
// chain the test is conditional, so only erase a trailing arm if its
// test can be skipped entirely.
pub(super) fn merge_equal_returns(body: &mut Vec<Stmt>, following: &mut Option<Stmt>) {
  while let Some(stmt) = body.last_mut() {
    match stmt {
      Stmt::If(test, yes, no) if test.explicit_skip().is_none() && !keeps_skipped_arm(test) => {
        let other = if no.is_empty() {
          following.as_slice()
        } else {
          no.as_slice()
        };
        if !same_return(yes, other) {
          break;
        }
        *following = yes.pop();
        match discard(test) {
          Stmt::Empty => {
            body.pop();
          }
          action => {
            *stmt = action;
            break;
          }
        }
      }
      Stmt::ElseIf(arms, no) => {
        let other = if no.is_empty() {
          following.as_slice()
        } else {
          no.as_slice()
        };
        while arms.len() > 1
          && arms.last().is_some_and(|(test, yes)| {
            test.explicit_skip().is_none()
              && !keeps_skipped_arm(test)
              && same_return(yes, other)
              && discardable(test)
          })
        {
          arms.pop();
        }
        if arms.len() != 1 {
          break;
        }
        let (test, yes) = arms.pop().unwrap();
        *stmt = Stmt::If(test, yes, std::mem::take(no));
      }
      _ => break,
    }
  }
}
