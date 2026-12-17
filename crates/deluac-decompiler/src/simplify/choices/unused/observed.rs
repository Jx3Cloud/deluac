//! Preserve writes that can be seen from a later lookup, even when
//! the branch itself has no work left.
use super::{comparison_operand, discardable, effects, guarded, has_label, operand, outcome};
use crate::ir::{Condition, Expr, Stmt, UnaryOp};
use Expr::*;

pub(super) fn discard(test: &Condition) -> Stmt {
  if test.retains_negation() {
    return Stmt::If(test.clone(), vec![], vec![]);
  }
  // A comparison takes a value, so both paths already wrote the
  // operand to the slot. A plain truth test can bypass that write.
  if let Some(expr @ Binary("and" | "or", ..)) = comparison_operand(test) {
    return Stmt::If(Condition::synthetic(expr.clone()), vec![], vec![]);
  }
  if let Binary(op, first, last, _) = &test.expr {
    if matches!(**last, Bool(false)) {
      // A false fallback can clear an earlier value on a path which
      // skipped a call. Keep the short circuit that controls it.
      if *op == "or" && test.retains_write() {
        return Stmt::If(test.clone(), vec![], vec![]);
      }
      if *op == "and" && !matches!(**first, Unary(UnaryOp::Not, _)) {
        // Every truthy result is overwritten. A direct statement
        // call already discards its result.
        if matches!(&**first, Call(callee,..) if callee.inert()) {
          if let Some(stmt) = effects(first) {
            return stmt;
          }
        }
        return Stmt::If(test.clone(), vec![], vec![]);
      }
    }
  }
  // Do not store a false or nil prefix in the result slot when
  // the original condition skipped the call and its write.
  if let Binary(op @ ("and" | "or"), left, right, _) = operand(test) {
    if operand(left).inert() && !discardable(right) && outcome(test).is_none() {
      let action = discard(&test.clone().map_expr(|_| *right.clone()));
      return guarded(op, left, action);
    }
  }
  Stmt::If(
    test.clone().map_expr(|expr| operand(&expr).clone()),
    vec![],
    vec![],
  )
}

// An unconditional jump can leave an unreachable arm that still
// contributes to the stack size. Collapse consecutive skips without
// moving a possible callback into a slot left by the tested call.
pub(in crate::simplify::choices) fn preserve_frame(stmt: &mut Stmt, frame: Option<usize>) {
  use crate::ir::{binary, negate};
  // A jump over a high call can be the literal in `x and false and f()`.
  // Restore the skipped operand without emitting an empty true arm.
  if let Stmt::If(test, yes, no) = stmt {
    if matches!(test.expr, Bool(true)) && yes.is_empty() {
      if let [Stmt::If(last, arm, tail)] = no.as_mut_slice() {
        if tail.is_empty()
          && !has_label(arm)
          && frame.is_some_and(|top| crate::simplify::predicates::reaches_top(last, top))
        {
          *test = last.clone().map_expr(|e| binary("and", Bool(false), e));
          *yes = std::mem::take(arm);
          no.clear();
        }
      }
    }
  }
  match stmt {
    Stmt::If(test, yes, no) if test.retains_frame() && !discardable(test) && no.is_empty() => {
      let mut skipped = false;
      while let [Stmt::If(inner, body, dead)] = yes.as_mut_slice() {
        if !body.is_empty()
          || inner.explicit_skip().is_some()
          || !matches!(inner.expr, Bool(true))
          || dead.is_empty()
          || has_label(dead)
        {
          break;
        }
        *yes = std::mem::take(dead);
        skipped = true;
      }
      if skipped {
        // A literal true skips the arm without a LOADBOOL. Testing a
        // literal false on newer compilers can overwrite the result.
        test.expr = binary(
          "or",
          negate(std::mem::replace(&mut test.expr, Nil)),
          Bool(true),
        );
        std::mem::swap(yes, no);
      }
    }
    Stmt::While(setup, test, body, None)
      if test.retains_frame()
        && setup.is_empty()
        && matches!(body.as_slice(), [Stmt::Break, _, ..])
        && !has_label(body) =>
    {
      test.expr = binary("and", std::mem::replace(&mut test.expr, Nil), Bool(false));
      body.remove(0);
    }
    _ => {}
  }
  // A short-circuit test can have a separate literal as its final
  // operand. Keep that conditional write before pruning empty arms.
  if let Stmt::If(test, yes, no) = stmt {
    if let [Stmt::If(last, body, rest)] = yes.as_slice() {
      if test.observed_result()
        && test.explicit_skip().is_none()
        && last.explicit_skip().is_none()
        && last.retains_write()
        && no.is_empty()
        && body.is_empty()
        && rest.is_empty()
      {
        *test = test.clone().and(last.clone());
        yes.clear();
      }
    }
  }
}
