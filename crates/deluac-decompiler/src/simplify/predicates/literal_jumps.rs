//! Keep boolean selections intact across jumps in the Lua 5.1 compiler.
//! This runs after the last substitution, which can put a compound
//! expression where a local previously separated two short circuits.

use super::uncast;
use crate::func::Constant;
use crate::ir::{binary, boolean, Expr, Stmt};
use crate::simplify::{
  choices::{discardable, outcome},
  expressions::preserve_literal_test,
  operands,
};
use Expr::*;

// NOT on a constant may emit no instruction. A neutral literal such
// as the zero in "(x or y) and 0" can leave a previous jump pending
// even under a double negation. Keep the evaluation of an effectful
// test when a final constant determines the outcome.
fn as_boolean(mut test: Expr, constants: &[Constant]) -> Expr {
  if let Binary(op @ ("and" | "or"), first, last, _) = &mut test {
    if let Some(truth) = last.truth(constants).filter(|_| last.inert()) {
      if truth == (*op == "and") {
        return as_boolean(take(first), constants);
      }
      if discardable(first) {
        return Bool(truth);
      }
      return binary(op, as_boolean(take(first), constants), Bool(truth));
    }
  }
  if let Some(truth) = test.truth(constants).filter(|_| test.inert()) {
    return Bool(truth);
  }
  boolean(test)
}

fn take(value: &mut Expr) -> Expr {
  std::mem::replace(value, Nil)
}

// The caller needs an exact value on the selected edge. On the other
// edge it continues to another operand. Lua 5.1.2 can thread TESTSET
// past the true literal in "(x or y) and true or z", returning x itself.
// The dual case can return nil in place of false. A standalone "x and
// true" must still preserve the difference between nil and false.
// Return whether this expression now supplies a strict boolean.
fn visit(expr: &mut Expr, selected: Option<bool>, constants: &[Constant]) -> bool {
  preserve_literal_test(expr);
  if let Binary(op @ ("and" | "or"), first, last, _) = expr {
    let pass = *op == "and";
    let converted = visit(first, Some(!pass), constants);
    visit(last, selected, constants);
    let identity = matches!(**last, Bool(b) if b == pass);
    // A newly materialized boolean needs neither a second conversion
    // nor an inert fallback it can no longer reach.
    if converted && (identity || last.inert() && outcome(first) == Some(!pass)) {
      *expr = take(first);
      return true;
    }
    if selected == Some(pass) && identity && matches!(**first, Binary("and" | "or", ..)) {
      *expr = as_boolean(take(first), constants);
      return true;
    }
  } else {
    expr.for_each_operand(|v| {
      visit(v, None, constants);
    });
    if selected.is_some() {
      if let Some(operand) = uncast(expr) {
        if matches!(operand, Bool(_) | Nil | K(_) | Binary("and" | "or", ..)) {
          *expr = as_boolean(take(operand), constants);
          return true;
        }
      }
    }
  }
  false
}

pub(in crate::simplify) fn preserve(stmt: &mut Stmt, constants: &[Constant]) {
  let root = |e: &mut Expr| {
    visit(e, None, constants);
  };
  match stmt {
    Stmt::While(_, test, ..) | Stmt::Repeat(_, test, ..) => root(&mut test.expr),
    Stmt::ElseIf(arms, _) => {
      for (test, _) in arms {
        root(&mut test.expr);
      }
    }
    _ => operands(stmt, root),
  }
}
