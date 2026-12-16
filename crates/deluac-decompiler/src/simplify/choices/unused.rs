//! Keep any effects of evaluating a condition whose result is unused.

use crate::ir::{negate, Condition, Expr, Stmt, UnaryOp};
use Expr::*;

// Lua can call __eq for two tables or userdata. Comparing against a
// scalar constant cannot do that. When the result is ignored, only the
// other operand can have effects, even if that operand is itself a call.
fn operand(test: &Expr) -> &Expr {
  match test {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, value) | SingleResult(value) => operand(value),
    Binary("==" | "~=", a, b, _) if matches!(**a, Nil | Bool(_) | K(_)) => operand(b),
    Binary("==" | "~=", a, b, _) if matches!(**b, Nil | Bool(_) | K(_)) => operand(a),
    _ => test,
  }
}

fn discardable(test: &Expr) -> bool {
  let test = operand(test);
  match test {
    Binary("and" | "or", a, b, _) => discardable(a) && discardable(b),
    _ => test.inert() || matches!(test, Varargs),
  }
}

// An index, global lookup, arithmetic operation, or comparison may raise
// or run user code. The renderer can evaluate such a test in a short
// scope. A call can be emitted directly, with its results discarded.
fn effects(test: &Expr) -> Option<Stmt> {
  let test = operand(test);
  match test {
    Call(.., base) | Method(.., base) => Some(Stmt::Call {
      base: *base,
      expression: test.clone(),
    }),
    Binary(op @ ("and" | "or"), left, right, _) => match effects(right)? {
      Stmt::Empty => effects(left),
      action => {
        let guard = if *op == "and" {
          *left.clone()
        } else {
          negate(*left.clone())
        };
        Some(Stmt::If(Condition::synthetic(guard), vec![action], vec![]))
      }
    },
    _ if discardable(test) => Some(Stmt::Empty),
    _ => None,
  }
}

pub(super) fn remove_empty_branches(body: &mut Vec<Stmt>) {
  body.retain_mut(|stmt| {
    if let Stmt::If(test, yes, no) = stmt {
      if yes.is_empty() && test.explicit_skip().is_none() {
        if no.is_empty() {
          if let Some(action) = effects(test) {
            *stmt = action;
          }
        } else if let [Stmt::If(inner, then, tail)] = no.as_mut_slice() {
          if tail.is_empty() && inner.explicit_skip().is_none() {
            let left = negate(std::mem::replace(&mut test.expr, Nil));
            let right = std::mem::replace(&mut inner.expr, Nil);
            *test = Condition::synthetic(crate::ir::binary("and", left, right));
            *yes = std::mem::take(then);
            no.clear();
          }
        } else if !matches!(no.as_slice(), [Stmt::ElseIf(..)]) {
          test.expr = negate(std::mem::replace(&mut test.expr, Nil));
          std::mem::swap(yes, no);
        }
      }
    }
    !matches!(stmt, Stmt::Empty)
  });
}

fn same_return(yes: &[Stmt], no: &[Stmt]) -> bool {
  matches!((yes, no), ([Stmt::Return { values: a, .. }], [Stmt::Return { values: b, .. }]) if a == b)
}

// Reuse the original return, including its result count. In an elseif
// chain the test is conditional, so only erase a trailing arm if its
// test can be skipped entirely.
pub(super) fn merge_equal_returns(body: &mut Vec<Stmt>, following: &mut Option<Stmt>) {
  while let Some(stmt) = body.last_mut() {
    match stmt {
      Stmt::If(test, yes, no) if test.explicit_skip().is_none() => {
        let other = if no.is_empty() {
          following.as_slice()
        } else {
          no.as_slice()
        };
        if !same_return(yes, other) {
          break;
        }
        *following = yes.pop();
        match effects(test) {
          Some(Stmt::Empty) => {
            body.pop();
          }
          Some(action) => {
            *stmt = action;
            break;
          }
          None => {
            no.clear();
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
            test.explicit_skip().is_none() && same_return(yes, other) && discardable(test)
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
