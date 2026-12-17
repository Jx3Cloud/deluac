//! Simplify control flow once all lexical scopes have been recovered.
use crate::ir::{Condition, Expr, LocalScopeEnd, Stmt};
use crate::registers::Registers;
use crate::render::fits_expression;

// Conditional facts end at the first statement of an arm. A test
// at the entrance to a loop can also run on a later iteration.
pub(super) fn refine_tests(
  stmt: &mut Stmt,
  following: &mut [Stmt],
  constants: &[crate::func::Constant],
  frame: Option<usize>,
) {
  use crate::simplify::predicates::refine;
  let leading = |test: &Condition, taken: bool, body: &mut [Stmt]| {
    let mut first = body.first_mut();
    while let Some(Stmt::Locals(slots, inner, _)) = first {
      if test.expr.reads() & *slots != Registers::EMPTY {
        return;
      }
      first = inner.first_mut();
    }
    let Some(stmt) = first else {
      return;
    };
    let (expr, truth_only) = match stmt {
      Stmt::If(test, ..) => (&mut test.expr, true),
      Stmt::ElseIf(arms, _) if !arms.is_empty() => (&mut arms[0].0.expr, true),
      Stmt::Return { values, .. } if !values.is_empty() => (&mut values[0], false),
      Stmt::Set(to, values)
        if matches!(to.as_slice(), [Expr::Reg(_) | Expr::Up(_)]) && values.len() == 1 =>
      {
        (&mut values[0], false)
      }
      _ => return,
    };
    refine(test, taken, expr, truth_only, constants, frame);
  };
  let (last, tail, exits_all) = match stmt {
    Stmt::If(test, yes, no) => {
      leading(test, true, yes);
      (test, no, exits(yes))
    }
    Stmt::ElseIf(arms, tail) => {
      let Some(((first, yes), rest)) = arms.split_first_mut() else {
        return;
      };
      leading(first, true, yes);
      let mut all = exits(yes);
      let mut previous = first;
      for (test, body) in rest {
        refine(previous, false, &mut test.expr, true, constants, frame);
        if matches!(test.expr, Expr::Bool(false) | Expr::Nil) {
          continue;
        }
        leading(test, true, body);
        all &= exits(body);
        previous = test;
      }
      (previous, tail, all)
    }
    _ => return,
  };
  // A failure guard leaves just one way to reach the next statement.
  if tail.is_empty() && exits_all {
    leading(last, false, following);
  } else {
    leading(last, false, tail);
  }
}

// The renderer can spell a lone conditional in an else arm as elseif.
// Give all those tests a shared view of the final fallback before
// deciding whether it can be lifted or folded into a return.
pub(super) fn collect_alternatives(stmt: &mut Stmt) {
  if matches!(stmt, Stmt::If(test, ..) if test.jump_literal() || super::unused::keeps_skipped_arm(test))
  {
    return;
  }
  let (Stmt::If(_, _, tail) | Stmt::ElseIf(_, tail)) = stmt else {
    return;
  };
  if !matches!(tail.as_slice(), [Stmt::If(..) | Stmt::ElseIf(..)]) {
    return;
  }
  let mut current = std::mem::replace(stmt, Stmt::Empty);
  let mut arms = Vec::new();
  loop {
    let mut tail = match current {
      Stmt::If(test, arm, tail) => {
        arms.push((test, arm));
        tail
      }
      Stmt::ElseIf(chain, tail) => {
        arms.extend(chain);
        tail
      }
      _ => unreachable!(),
    };
    if !matches!(tail.as_slice(), [Stmt::If(..) | Stmt::ElseIf(..)]) {
      *stmt = Stmt::ElseIf(arms, tail);
      return;
    }
    current = tail.pop().unwrap();
  }
}

// An empty outer alternative and a single inner conditional have the
// same failure path. Neither introduces a binding before the second test.
pub(super) fn combine_tests(body: &mut Vec<Stmt>) {
  for stmt in &mut *body {
    if let Stmt::ElseIf(arms, tail) = stmt {
      // Sibling arms are mutually exclusive. Unlike consecutive
      // statements, even a nonterminal action can execute only once.
      arms.dedup_by(|(right, b), (left, a)| {
        (same_exit(a, b) || matches!(a.as_slice(), [Stmt::Call { .. } | Stmt::Set(..)]) && a == b)
          && merge_tests(left, right)
      });
      if arms.len() == 1 {
        let (test, arm) = arms.pop().unwrap();
        *stmt = Stmt::If(test, arm, std::mem::take(tail));
      }
    }
    let Stmt::If(test, yes, no) = stmt else {
      continue;
    };
    let [Stmt::If(inner, arm, rest)] = yes.as_mut_slice() else {
      continue;
    };
    if no.is_empty() && rest.is_empty() && !(arm.is_empty() && inner.observed_result()) {
      let combined = test.clone().and(inner.clone());
      if fits_expression(&combined) {
        *test = combined;
        *yes = std::mem::take(arm);
      }
    }
  }

  // The second test is conditional on the first having failed. Merge
  // only identical exits, retaining the original list of return values.
  body.dedup_by(|later, earlier| {
    let (Stmt::If(left, a, no), Stmt::If(right, b, rest)) = (earlier, later) else {
      return false;
    };
    no.is_empty() && rest.is_empty() && same_exit(a, b) && merge_tests(left, right)
  });
}

fn same_exit(a: &[Stmt], b: &[Stmt]) -> bool {
  match (a, b) {
    ([Stmt::Return { values: a, .. }], [Stmt::Return { values: b, .. }]) => a == b,
    ([Stmt::Break], [Stmt::Break]) => true,
    // JumpSite equality includes the closing and escaping upvalues.
    ([Stmt::Goto { .. }], [Stmt::Goto { .. }]) => a == b,
    _ => false,
  }
}

pub(super) fn merge_tests(left: &mut Condition, right: &Condition) -> bool {
  if (left.observed_result() || left.retains_write()) && super::unused::outcome(left).is_some() {
    return false;
  }
  let combined = left.clone().or(right.clone());
  if !fits_expression(&combined) {
    return false;
  }
  *left = combined;
  true
}

fn exits(arm: &[Stmt]) -> bool {
  arm.last().is_some_and(leaves_block)
}

// A break ends the current path only within its own loop. Do not
// propagate it through the loop statement or past a terminal label.
fn leaves_block(stmt: &Stmt) -> bool {
  match stmt {
    Stmt::Return { .. } | Stmt::Break => true,
    Stmt::If(_, yes, no) => exits(yes) && exits(no),
    Stmt::ElseIf(arms, tail) => exits(tail) && arms.iter().all(|(_, arm)| exits(arm)),
    Stmt::Locals(_, body, end) => !matches!(end, LocalScopeEnd::Label(_)) && exits(body),
    _ => false,
  }
}

// Lua allows another statement after a conditional even when all
// alternatives exit. A label in that suffix can still have predecessors.
pub(super) fn trim_unreachable(body: &mut Vec<Stmt>) {
  if let Some(index) = body.iter().position(leaves_block) {
    let tail = &body[index + 1..];
    if !super::unused::has_label(tail) {
      body.truncate(index + 1);
    }
  }
}

// No new declarations may reach a continuation. A terminal return can
// keep its straight-line setup, since those locals end at the same exit.
// Nested conditionals and loops retain their own scopes.
pub(super) fn can_move(arm: &[Stmt], at_end: bool) -> bool {
  let returning = at_end && matches!(arm.last(), Some(Stmt::Return { .. }));
  arm.iter().all(|stmt| match stmt {
    Stmt::Call { .. }
    | Stmt::If(..)
    | Stmt::ElseIf(..)
    | Stmt::For(..)
    | Stmt::Each(..)
    | Stmt::While(..)
    | Stmt::Repeat(..) => true,
    Stmt::Set(to, _) => {
      to.attributes.is_empty()
        && !to.declares_globals
        && (returning
          || to
            .iter()
            .all(|t| matches!(t, Expr::Field(..) | Expr::Up(_) | Expr::Global(_))))
    }
    Stmt::Return { .. } | Stmt::Break => at_end,
    _ => false,
  })
}

// The next statement consumes this slot on either path. A local private
// to one arm would have to stay inside its original scope.
fn supplies_next(action: &[Stmt], next: Option<&Stmt>) -> bool {
  let ([Stmt::Set(to, values)], Some(next)) = (action, next) else {
    return false;
  };
  let ([Expr::Reg(slot)], [value]) = (to.as_slice(), values.as_slice()) else {
    return false;
  };
  to.attributes.is_empty()
    && !to.declares_globals
    && value.inert()
    && super::super::live_in(next, Registers::EMPTY, Registers::EMPTY).contains(*slot)
}

fn take_continuation(stmt: &mut Stmt, at_end: bool, next: Option<&Stmt>) -> Option<Vec<Stmt>> {
  if let Stmt::ElseIf(arms, tail) = stmt {
    // Falling through even one earlier arm still skips the fallback.
    return (!tail.is_empty()
      && !matches!(tail.as_slice(), [Stmt::If(..) | Stmt::ElseIf(..)])
      && arms.iter().all(|(_, arm)| exits(arm))
      && can_move(tail, at_end))
    .then(|| std::mem::take(tail));
  }
  let Stmt::If(test, yes, no) = stmt else {
    return None;
  };
  // A shared action is unconditional. Keep the evaluation of the
  // test, including calls and any observable lookup, ahead of it.
  if matches!(yes.as_slice(), [Stmt::Call { .. } | Stmt::Set(..)])
    && yes == no
    && (can_move(yes, false) || supplies_next(yes, next))
  {
    let tail = std::mem::take(no);
    *stmt = super::unused::discard(test);
    return Some(tail);
  }
  // A single nested conditional already prints as an elseif.
  if yes.is_empty() || no.is_empty() || matches!(no.as_slice(), [Stmt::If(..) | Stmt::ElseIf(..)]) {
    return None;
  }
  if !test.retains_write()
    && no.len() == 1
    && exits(no)
    && (yes.len() > 1 || !exits(yes))
    && can_move(yes, at_end)
  {
    test.expr = std::mem::replace(&mut test.expr, Expr::Nil).inverted_test();
    std::mem::swap(yes, no);
  } else if !exits(yes) || !can_move(no, at_end) {
    return None;
  }
  Some(std::mem::take(no))
}

// Keep the optional following return separate. Both alternatives can
// bypass it, even when the compiler appended it to the function.
pub(super) fn lift_exits(body: &mut Vec<Stmt>, following: &mut Option<Stmt>, preserve_last: bool) {
  let mut edits = Vec::new();
  let end = body.len();
  for i in 0..end {
    if preserve_last && i + 1 == end {
      break;
    }
    let (stmt, rest) = body[i..].split_first_mut().unwrap();
    let next = rest.first().or(following.as_ref());
    if let Some(tail) = take_continuation(stmt, i + 1 == end, next) {
      if exits(&tail) {
        *following = None;
      }
      edits.push((i, tail));
    }
  }
  if edits.is_empty() {
    return;
  }
  let mut original = std::mem::take(body).into_iter();
  body.reserve(end + edits.iter().map(|(_, tail)| tail.len()).sum::<usize>());
  let mut offset = 0;
  for (i, tail) in edits {
    body.extend(original.by_ref().take(i + 1 - offset));
    body.extend(tail);
    offset = i + 1;
  }
  body.extend(original);
  body.retain(|stmt| !matches!(stmt, Stmt::Empty));
}
