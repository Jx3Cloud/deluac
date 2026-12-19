//! Factor common short-circuit terms without treating Lua operands as booleans.
use super::Needed;
use crate::ir::{binary, Expr};
use Expr::*;

// Flatten just the leading run of the same operator. Each remaining
// operand of `a and b and c` keeps its order and short-circuit edge.
fn first_term<'a>(op: &str, mut expr: &'a Expr) -> &'a Expr {
  while let Binary(inner, left, _, None) = expr {
    if *inner != op {
      break;
    }
    expr = left;
  }
  expr
}

fn after_first(op: &'static str, left: &Expr, right: &Expr) -> Expr {
  if let Binary(inner, a, b, None) = left {
    if *inner == op {
      return binary(op, after_first(op, a, b), right.clone());
    }
  }
  right.clone()
}

fn same_operand(x: &Expr, y: &Expr) -> Option<Expr> {
  x.common_binding(y)
    .or_else(|| (x == y && !matches!(x, Varargs)).then(|| x.clone()))
}

impl Needed {
  fn shared_prefix(self, outer: &'static str, left: &Expr, right: &Expr) -> Option<Expr> {
    let (Binary(inner, a, b, None), Binary(other, c, d, None)) = (left, right) else {
      return None;
    };
    if *inner == outer || inner != other {
      return None;
    }
    let term = same_operand(first_term(inner, a), first_term(inner, c))?;
    // Only the rest of the left operand can run between reads of
    // the prefix. A direct local test also leaves all temporaries intact.
    if (self.frame.is_some() && !matches!(term, Reg(_) | RetainedLocal(_)))
      || !(term.stable_with(self.stable) || left.callback_free())
    {
      return None;
    }
    let x = after_first(inner, a, b);
    let y = after_first(inner, c, d);
    Some(binary(inner, term, binary(outer, x, y)))
  }

  // A short circuit can produce a value on either path. A shared
  // prefix factors exactly, but sharing the last operand can change
  // which falsy (or truthy) value escapes the expression.
  pub(super) fn factor(self, and: bool, left: &Expr, right: &Expr) -> Option<Expr> {
    let Binary(inner @ ("and" | "or"), a, b, None) = left else {
      return None;
    };
    let outer = if and { "and" } else { "or" };
    if let Some(result) = self.shared_prefix(outer, left, right) {
      return Some(result);
    }
    if self.frame.is_some() || !left.callback_free() || !right.callback_free() {
      return None;
    }
    if left == right {
      return Some(left.clone());
    }
    if *inner == outer {
      // In a test, the first term must already have passed for the
      // last one to run. In a return, "a and b and a" can return a.
      if !self.observes(and) || a.is_boolean() && b.is_boolean() {
        return Some(binary(outer, same_operand(a, right)?, (**b).clone()));
      }
      return None;
    }
    // (a and b) or b selects b even when b is nil or false.
    if let Some(term) = same_operand(b, right) {
      return Some(term);
    }
    if !self.observes(!and) {
      if let Some(term) = same_operand(a, right) {
        return Some(term);
      }
    }
    let Binary(other, c, d, None) = right else {
      return None;
    };
    if inner != other {
      return None;
    }
    // If a passed and b failed, the original can return c instead
    // of b. Only the truth of that edge may be used here.
    if self.observes(and) {
      return None;
    }
    let term = same_operand(b, d)?;
    let choice = binary(outer, (**a).clone(), (**c).clone());
    Some(binary(inner, choice, term))
  }
}
