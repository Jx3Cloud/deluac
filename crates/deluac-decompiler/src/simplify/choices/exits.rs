//! Simplify only paths that fall off the end of the current function.
use super::guards::{self, terms, MAX_JOINED_TERMS};
use super::{unused, BlockEnd};
use crate::ir::{Expr, LocalScopeEnd, Stmt};
use crate::source::OptimizationLevel;

fn just_return(arm: &[Stmt]) -> bool {
  matches!(arm, [Stmt::Return { values, .. }] if values.is_empty())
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

pub(crate) fn simplify_function_exits(body: &mut Vec<Stmt>, optimization: OptimizationLevel) {
  if optimization == OptimizationLevel::Readable {
    trim_final_returns(body);
  }
  // A layout-preserving function can still make a fallthrough explicit.
  // Keep the original return and its register reservations until the
  // compiler-specific implicit return pass.
  let exit = body.pop_if(|stmt| matches!(stmt, Stmt::Return { values, .. } if values.is_empty()));
  // Choose the shape after joining short tests and dispatchers. Running
  // those rewrites again would fold the guard back around its continuation.
  lift_terminal_guards(body);
  body.extend(exit);
}

fn nested_control(body: &[Stmt]) -> bool {
  body.iter().any(|stmt| match stmt {
    Stmt::If(..)
    | Stmt::ElseIf(..)
    | Stmt::For(..)
    | Stmt::Each(..)
    | Stmt::While(..)
    | Stmt::Repeat(..) => true,
    Stmt::Locals(_, inner, LocalScopeEnd::Inferred | LocalScopeEnd::Shared) => {
      nested_control(inner)
    }
    _ => false,
  })
}

// A failed test at the end of the function already returns zero values.
// Make that path explicit only when the other path contains control flow
// that would otherwise have to stay indented under the test. Never visit
// a loop body as a function continuation.
fn lift_terminal_guards(body: &mut Vec<Stmt>) {
  match body.last_mut() {
    Some(Stmt::If(test, yes, no)) => {
      lift_terminal_guards(yes);
      lift_terminal_guards(no);
      if no.is_empty()
        && !test.retains_write()
        && !test.retains_negation()
        && !unused::keeps_skipped_arm(test)
        && nested_control(yes)
        && !guards::transfer(yes)
      {
        let inverted = test.expr.clone().inverted_test();
        if crate::render::fits_expression(&inverted) {
          test.expr = inverted;
          let mut continuation = std::mem::replace(yes, vec![Stmt::synthetic_return(Vec::new())]);
          body.append(&mut continuation);
        }
      }
    }
    Some(Stmt::ElseIf(arms, tail)) => {
      for (_, arm) in arms {
        lift_terminal_guards(arm);
      }
      lift_terminal_guards(tail);
    }
    Some(Stmt::Locals(_, inner, LocalScopeEnd::Inferred | LocalScopeEnd::Shared)) => {
      lift_terminal_guards(inner);
    }
    _ => {}
  }
}

fn trim_final_returns(body: &mut Vec<Stmt>) -> bool {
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
