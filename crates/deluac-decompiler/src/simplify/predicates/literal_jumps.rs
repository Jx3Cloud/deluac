//! Keep boolean selections intact across jumps in the Lua 5.1 compiler.
//! This runs after the last substitution, which can put a compound
//! expression where a local previously separated two short circuits.

use crate::func::Constant;
use crate::ir::{binary, boolean, Expr, Stmt, UnaryOp};
use crate::simplify::{
  choices::{discardable, outcome},
  expressions::preserve_literal_test,
  operands,
};
use Expr::*;

// A final literal can let Lua 5.1.2 thread an earlier TESTSET past
// NOT. Under "not ((x or y) and nil) or z" this can yield x instead
// of true. The last operand of a nested short circuit can end in a
// literal too. Keep each early exit boolean before joining the paths.
fn ends_in_literal(mut test: &Expr) -> bool {
  while let Binary("and" | "or", _, tail, _) = test {
    test = tail;
  }
  matches!(test, Bool(_) | Nil | K(_))
}

fn boolean_test(mut test: Expr, inverted: bool, constants: &[Constant]) -> Expr {
  if let Binary(op @ ("and" | "or"), first, last, _) = &mut test {
    if ends_in_literal(last) {
      let op = if (*op == "and") != inverted {
        "and"
      } else {
        "or"
      };
      let tail = boolean_test(take(last), inverted, constants);
      if let Bool(truth) = tail {
        if truth == (op == "and") {
          return boolean_test(take(first), inverted, constants);
        }
        if discardable(first) {
          return tail;
        }
      }
      return binary(op, boolean_test(take(first), inverted, constants), tail);
    }
  }
  if let Some(truth) = test.truth(constants).filter(|_| test.inert()) {
    return Bool(truth != inverted);
  }
  if inverted {
    Unary(UnaryOp::Not, Box::new(test))
  } else {
    boolean(test)
  }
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
      // "a and b and true" still has to test b before selecting true.
      // The early true edge of "a or b" can bypass the literal.
      if matches!(&**first, Binary(inner, _, tail, _) if inner == op
        && matches!(**tail, Reg(_) | RetainedLocal(_) | Field(..) | Call(..) | Method(..)))
      {
        return false;
      }
      *expr = boolean_test(take(first), false, constants);
      return true;
    }
  } else {
    expr.for_each_operand(|v| {
      visit(v, None, constants);
    });
    if selected.is_some() {
      // A substitution can also place a negated test under "not not".
      // The parity selects the result while either form yields a boolean.
      let mut input = &mut *expr;
      let mut count = 0;
      while let Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) = input {
        count += 1;
        input = inner;
      }
      if count > 0 && ends_in_literal(input)
        || count == 2 && matches!(input, Binary("and" | "or", ..))
      {
        *expr = boolean_test(take(input), count % 2 == 1, constants);
        return true;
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
