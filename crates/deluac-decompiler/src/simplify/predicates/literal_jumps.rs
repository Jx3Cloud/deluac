//! Preserve tested literals and boolean results across short-circuit jumps.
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

// If x fails in "(x and y or true) or fallback", Lua 5.1.2 can
// thread its jump past the literal and return x. Make the path
// select true directly. Keep the value of y when it succeeds. The
// dual case must keep nil distinct from false.
fn select_literal(mut terms: &mut Expr, join: &'static str, constants: &[Constant]) {
  while let Binary(op @ ("and" | "or"), first, last, _) = terms {
    // A boolean test already jumps to the correct boolean load.
    // Inverting a leading NOT would emit an extra NOT before the
    // next lookup, overwriting a reference its callback can see.
    if *op != join && !first.is_boolean() {
      **first = boolean_test(take(first), true, constants);
      *op = join;
    }
    terms = last;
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
  visit_value(expr, selected, constants, false)
}

fn visit_value(
  expr: &mut Expr,
  selected: Option<bool>,
  constants: &[Constant],
  keep_slot: bool,
) -> bool {
  preserve_literal_test(expr);
  if let Binary(op @ ("and" | "or"), first, last, _) = expr {
    let pass = *op == "and";
    let converted = visit(first, Some(!pass), constants);
    visit(last, selected, constants);
    if selected == Some(!pass) && matches!(**last, Bool(b) if b != pass) {
      select_literal(first, op, constants);
    }
    let identity = matches!(**last, Bool(b) if b == pass);
    // A newly materialized boolean needs neither a second conversion
    // nor an inert fallback it can no longer reach.
    if converted
      && !(keep_slot && matches!(**first, Bool(_)))
      && (identity || last.inert() && outcome(first) == Some(!pass))
    {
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

// NOT folds the last literal before the compiler emits its test.
// In "not ((x and y or nil) and true) or z", omitting "and true"
// removes the nil test. On Lua 5.1.2 a pending jump can then become
// a TESTSET that returns x. Restore the test on the selected edge,
// where the surrounding NOT observes only the operand's truthiness.
fn tested_literal(expr: &mut Expr, selected: Option<bool>, constants: &[Constant]) {
  if let Binary(op @ ("and" | "or"), a, b, _) = expr {
    tested_literal(a, Some(*op == "or"), constants);
    tested_literal(b, selected, constants);
    return;
  }
  expr.for_each_operand(|child| tested_literal(child, None, constants));
  let (Some(selected), Unary(UnaryOp::Not | UnaryOp::MaterializedNot, operand)) = (selected, expr)
  else {
    return;
  };
  let mut truth = !selected;
  let mut test = operand.as_mut();
  while let Unary(UnaryOp::Not | UnaryOp::MaterializedNot, operand) = test {
    truth = !truth;
    test = operand;
  }
  let mut last = &*test;
  while let Binary("and" | "or", _, inner, _) = last {
    last = inner;
  }
  if matches!(last, Nil | K(_) | Bool(_)) && last.truth(constants) == Some(truth) {
    let op = if truth { "or" } else { "and" };
    *test = binary(op, take(test), Bool(!truth));
  }
}

// A readable function can temporarily use roundtrip layout while
// recovering local slots. Only the final roundtrip target needs the
// literal tests. Readable source can choose a different boolean form.
pub(crate) fn preserve_tested_literals(body: &mut [Stmt], constants: &[Constant]) {
  for stmt in body {
    match stmt {
      Stmt::If(_, yes, no) | Stmt::While(yes, _, no, _) => {
        preserve_tested_literals(yes, constants);
        preserve_tested_literals(no, constants);
      }
      Stmt::ElseIf(arms, tail) => {
        for (_, arm) in arms {
          preserve_tested_literals(arm, constants);
        }
        preserve_tested_literals(tail, constants);
      }
      Stmt::Each(_, _, _, inner, _)
      | Stmt::For(_, _, inner, _)
      | Stmt::Locals(_, inner, _)
      | Stmt::Repeat(inner, ..) => preserve_tested_literals(inner, constants),
      _ => {}
    }
    roots(stmt, |expr| tested_literal(expr, None, constants));
  }
}

pub(in crate::simplify) fn preserve(stmt: &mut Stmt, constants: &[Constant], observed: bool) {
  // SETTABLE accepts a literal without ever writing a register.
  // A direct field store could then leave a previous reference in
  // the value slot when the __newindex callback runs.
  let keep_slot =
    observed && matches!(stmt, Stmt::Set(to, _) if matches!(to.as_slice(),[Field(..)]));
  roots(stmt, |expr| {
    visit_value(expr, None, constants, keep_slot);
  });
}

fn roots(stmt: &mut Stmt, mut root: impl FnMut(&mut Expr)) {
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
