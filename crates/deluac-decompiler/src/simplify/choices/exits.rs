//! Simplify only paths that fall off the end of the current function.
use super::{guards, unused, BlockEnd};
use crate::ir::{Expr, LocalScopeEnd, Stmt, UnaryOp};

const MAX_JOINED_TERMS: usize = 3;

fn just_return(arm: &[Stmt]) -> bool {
  matches!(arm, [Stmt::Return { values, .. }] if values.is_empty())
}

// The final branch may have become a nested guard. Keep long
// conditions separate so an extra term cannot obscure the main test.
fn terms(test: &Expr) -> usize {
  match test {
    Expr::Binary("and" | "or", left, right, _) => terms(left) + terms(right),
    Expr::Unary(UnaryOp::Not | UnaryOp::MaterializedNot, value) => terms(value),
    _ => 1,
  }
}

fn cleanup(stmt: Stmt) -> Vec<Stmt> {
  let mut tail = vec![stmt];
  unused::remove_empty_branches(&mut tail, BlockEnd::Ordinary);
  if let [Stmt::If(test, yes, _)] = tail.as_slice() {
    if let [Stmt::If(inner, ..)] = yes.as_slice() {
      if terms(test) + terms(inner) > MAX_JOINED_TERMS {
        return tail;
      }
    }
  }
  guards::combine_tests(&mut tail);
  tail
}

pub(crate) fn trim_final_returns(body: &mut Vec<Stmt>) -> bool {
  let mut changed = false;
  while let Some(stmt) = body.last_mut() {
    let edited = match stmt {
      Stmt::Return { values, .. } if values.is_empty() => {
        body.pop();
        changed = true;
        continue;
      }
      Stmt::If(_, yes, no) => {
        let mut edited = trim_final_returns(no);
        if no.is_empty() || !just_return(yes) {
          edited |= trim_final_returns(yes);
        }
        edited
      }
      Stmt::ElseIf(arms, tail) => {
        let mut edited = trim_final_returns(tail);
        // Keeping a bare exit in the middle avoids nesting every
        // later alternative under its negated condition.
        let mut later = !tail.is_empty();
        for (_, arm) in arms.iter_mut().rev() {
          if !later || !just_return(arm) {
            edited |= trim_final_returns(arm);
          }
          later |= !arm.is_empty();
        }
        edited
      }
      Stmt::Locals(_, inner, end) if !matches!(end, LocalScopeEnd::Label(_)) => {
        changed |= trim_final_returns(inner);
        break;
      }
      // The end of a loop body goes back to its header or test.
      // In particular it is never a function exit.
      _ => break,
    };
    if !edited {
      break;
    }
    changed = true;
    let mut tail = cleanup(body.pop().unwrap());
    if !tail.is_empty() {
      body.append(&mut tail);
      break;
    }
  }
  combine_actions(body) || changed
}

// The final action moves one level deeper. Leave callbacks, table
// constructors and other long expressions after an early exit.
fn simple_operand(e: &Expr) -> bool {
  match e {
    Expr::Field(a, b) | Expr::Binary(_, a, b, _) => a.inert() && b.inert(),
    Expr::Unary(_, a) => a.inert(),
    Expr::Varargs => true,
    _ => e.inert(),
  }
}

fn short_action(stmt: &Stmt) -> bool {
  match stmt {
    Stmt::Call {
      expression: Expr::Call(f, args, _) | Expr::Method(f, _, args, _),
      ..
    } => simple_operand(f) && args.iter().all(simple_operand),
    Stmt::Set(to, values) if !to.declares_globals && to.attributes.is_empty() => {
      let ([target], [value]) = (to.as_slice(), values.as_slice()) else {
        return false;
      };
      matches!(target, Expr::Field(..) | Expr::Up(_) | Expr::Global(_))
        && simple_operand(target)
        && simple_operand(value)
    }
    _ => false,
  }
}

// These actions retain their original scope and indentation. Only
// the final fallback moves one level deeper into the chain.
fn action_exit(arm: &[Stmt]) -> bool {
  let [actions @ .., end] = arm else {
    return false;
  };
  if !actions
    .iter()
    .all(|stmt| matches!(stmt, Stmt::Call { .. } | Stmt::Set(..)))
  {
    return false;
  }
  match end {
    Stmt::Return { values, .. } => !actions.is_empty() && values.is_empty(),
    Stmt::Locals(_, inner, end) => !matches!(end, LocalScopeEnd::Label(_)) && action_exit(inner),
    _ => false,
  }
}

fn actions(stmt: &Stmt) -> bool {
  match stmt {
    Stmt::If(_, yes, no) => no.is_empty() && action_exit(yes),
    Stmt::ElseIf(arms, no) => {
      no.is_empty() && !arms.is_empty() && arms.iter().all(|(_, arm)| action_exit(arm))
    }
    _ => false,
  }
}

// Join a short run of guarded actions into a single flat dispatcher.
fn combine_actions(body: &mut Vec<Stmt>) -> bool {
  let Some((last, prefix)) = body.split_last() else {
    return false;
  };
  let guarded = match prefix.last() {
    Some(Stmt::If(test, yes, no)) if no.is_empty() && just_return(yes) => {
      let last_terms = match last {
        Stmt::If(inner, ..) => terms(inner),
        _ => 1,
      };
      terms(test) + last_terms <= MAX_JOINED_TERMS
    }
    _ => false,
  };
  match last {
    // A leading bare return can become another test of a single
    // condition. Keep an entire dispatcher flat after such a guard.
    Stmt::If(_, _, no) if no.is_empty() || !guarded => {}
    Stmt::ElseIf(..) if !guarded => {}
    stmt if short_action(stmt) => {}
    _ => return false,
  }
  // Two short fallback actions fit a chain of alternatives. For
  // a single guard they would only add indentation.
  let (prefix, pair) = match prefix.split_last() {
    Some((previous, rest)) if short_action(last) && short_action(previous) => (rest, true),
    _ => (prefix, false),
  };
  let count = if guarded {
    1
  } else {
    prefix.iter().rev().take_while(|s| actions(s)).count()
  };
  let multiple =
    count > 1 || matches!(prefix.last(), Some(Stmt::ElseIf(arms, _)) if arms.len() > 1);
  if count == 0 || pair && !multiple {
    return false;
  }
  let tail = body.split_off(prefix.len());
  let mut arms = Vec::new();
  for guard in body.drain(body.len() - count..) {
    match guard {
      Stmt::If(test, yes, _) => arms.push((test, yes)),
      Stmt::ElseIf(chain, _) => arms.extend(chain),
      _ => unreachable!(),
    }
  }
  for (_, arm) in &mut arms {
    trim_final_returns(arm);
  }
  let mut stmt = Stmt::ElseIf(arms, tail);
  if !guarded {
    guards::collect_alternatives(&mut stmt);
  }
  let mut tail = cleanup(stmt);
  // Identical arms can now share an action, retaining test effects.
  guards::lift_exits(
    &mut tail,
    &mut None,
    false,
    crate::registers::Registers::EMPTY,
  );
  body.append(&mut tail);
  true
}
