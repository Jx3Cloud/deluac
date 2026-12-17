//! Normalize expressions while preserving side effects and Lua value semantics.
use super::predicates::TestValue;
use crate::func::Constant;
use crate::ir::{boolean, invert_guard, negate, Expr, UnaryOp};
use crate::registers::Registers as Live;
use crate::source::OptimizationLevel;
use Expr::*;

impl Expr {
  pub(super) fn for_each_operand(&mut self, mut visit: impl FnMut(&mut Expr)) {
    match self {
      Field(a, b) | Binary(_, a, b, _) => {
        visit(a);
        visit(b);
      }
      Unary(_, a) | Spread(a) | SingleResult(a) => visit(a),
      Call(f, args, _) | Method(f, _, args, _) => {
        visit(f);
        args.iter_mut().for_each(visit);
      }
      Table { fields, .. } => {
        for (key, value) in fields {
          if let Some(key) = key {
            visit(key);
          }
          visit(value);
        }
      }
      _ => {}
    }
  }

  // Both operands must refer to one binding. If either needs an existing
  // local, substituting its earlier definition is still unsafe.
  pub(super) fn common_binding(&self, other: &Expr) -> Option<Expr> {
    match (self, other) {
      (Reg(x), Reg(y)) | (Up(x), Up(y)) if x == y => Some(self.clone()),
      (Reg(x) | RetainedLocal(x), Reg(y) | RetainedLocal(y)) if x == y => Some(RetainedLocal(*x)),
      _ => None,
    }
  }

  // Equality to nil, a boolean or a string identifies an exact value. If the
  // other path selects the binding, both paths select the binding.
  // Equal numbers can differ in subtype or sign, and reading a field
  // twice can invoke a metamethod twice.
  pub(super) fn selected_binding(
    &self,
    yes: &Expr,
    no: &Expr,
    constants: &[Constant],
  ) -> Option<Expr> {
    let Binary(op @ ("==" | "~="), x, y, _) = self else {
      return None;
    };
    let (literal, value) = if *op == "==" { (yes, no) } else { (no, yes) };
    let (binding, other) = match x.common_binding(value) {
      Some(binding) => (binding, &**y),
      None => (y.common_binding(value)?, &**x),
    };
    if let (K(i), K(j)) = (other, literal) {
      if let Some(text) = constants.get(*i)?.as_string() {
        return (Some(text) == constants.get(*j)?.as_string()).then_some(binding);
      }
    }
    (TestValue::literal(other, constants)? == TestValue::literal(literal, constants)?)
      .then_some(binding)
  }

  pub(super) fn negations_needed(&self) -> usize {
    match self {
      Unary(UnaryOp::Not, _) | Binary("==" | "~=", _, _, _) => 0,
      Binary("and" | "or", a, b, _) => a.negations_needed() + b.negations_needed(),
      _ => 1,
    }
  }
  // In a truth context De Morgan's laws can cancel existing negations
  // and invert equalities. Keep a single NOT around other predicates.
  // Flipping an ordering comparison would change NaN and metamethod cases.
  pub(crate) fn inverted_test(self) -> Self {
    if self.negations_needed() <= 1 {
      invert_guard(self)
    } else {
      negate(self)
    }
  }

  fn boolean_literal(&self, constants: &[Constant]) -> Option<bool> {
    match TestValue::literal(self, constants)? {
      TestValue::Bool(value) => Some(value),
      _ => None,
    }
  }

  pub(super) fn inert(&self) -> bool {
    matches!(
      self,
      Reg(_) | RetainedLocal(_) | K(_) | Bool(_) | Nil | Up(_) | TableUpvalue(_) | LegacyArgs
    )
  }
  pub(super) fn truth(&self, constants: &[Constant]) -> Option<bool> {
    match self {
      Table { .. } | Closure { .. } | LegacyArgs => Some(true),
      Nil => Some(false),
      Bool(b) => Some(*b),
      K(i) => Some(!matches!(
        constants.get(*i)?,
        Constant::Nil | Constant::Bool(false)
      )),
      _ => None,
    }
  }
}

// A logical operand may be any Lua value. Removing a comparison or a
// trailing literal must preserve false versus nil and the exact value
// returned on the other edge. A pair of complementary literals converts
// either edge to a strict boolean.
pub(super) fn simplify_boolean(expr: &mut Expr, constants: &[Constant]) -> bool {
  let Binary(op, left, right, _) = expr else {
    return false;
  };
  let take = |value: &mut Expr| std::mem::replace(value, Nil);
  match *op {
    "==" | "~=" => {
      let (value, expected) = if let Some(expected) = right.boolean_literal(constants) {
        (left, expected)
      } else if let Some(expected) = left.boolean_literal(constants) {
        (right, expected)
      } else {
        return false;
      };
      if !value.is_boolean() {
        return false;
      }
      let value = take(value);
      *expr = if expected == (*op == "==") {
        value
      } else {
        boolean(value.inverted_test())
      };
    }
    "and" | "or" => {
      let identity = *op == "and";
      // For x == true or x (or x ~= false and x), the bypass
      // returns exactly the binding's value. Nil does not imply false.
      if matches!(**left, Binary("==" | "~=", ..)) {
        let binding = if identity {
          left.selected_binding(right, &Bool(false), constants)
        } else {
          left.selected_binding(&Bool(true), right, constants)
        };
        if let Some(value) = binding {
          *expr = value;
          return true;
        }
      }
      if right.boolean_literal(constants) != Some(identity) {
        return false;
      }
      if left.is_boolean() {
        *expr = take(left);
      } else if let Binary(inner @ ("and" | "or"), test, other, _) = &mut **left {
        if *inner == *op || other.boolean_literal(constants) != Some(!identity) {
          return false;
        }
        *expr = boolean(take(test));
      } else {
        return false;
      }
    }
    _ => return false,
  }
  true
}

pub(crate) fn simplify_expr(
  e: &mut Expr,
  pins: Live,
  constants: &[Constant],
  optimization: OptimizationLevel,
) -> bool {
  let mut changed = false;
  e.for_each_operand(|child| changed |= simplify_expr(child, pins, constants, optimization));
  if optimization == OptimizationLevel::Readable && simplify_boolean(e, constants) {
    return true;
  }
  if let Binary(op @ ("and" | "or"), left, right, _) = e {
    if optimization == OptimizationLevel::Readable {
      // The test and the selected value can carry different binding
      // requirements even when both read the same local.
      if let Some(binding) = left.common_binding(right) {
        *e = binding;
        return true;
      }
      if left.inert() && left == right {
        *e = std::mem::replace(&mut **left, Nil);
        return true;
      }
      if let Some(truth) = left.truth(constants) {
        // A truthy constructor can still evaluate fields with side effects.
        // Discard the tested operand only when its evaluation is inert.
        if truth == (*op == "or") {
          *e = std::mem::replace(&mut **left, Nil);
          return true;
        } else if left.inert() && !matches!(**right, Spread(_)) {
          *e = std::mem::replace(&mut **right, Nil);
          return true;
        }
      }
    }
  }
  if optimization == OptimizationLevel::Roundtrip && preserve_tested_operand(e) {
    return true;
  }
  if let Unary(UnaryOp::Not, inner) = e {
    if can_invert_terms(inner, optimization) {
      *e = boolean(invert_guard(std::mem::replace(&mut **inner, Nil)));
      return true;
    }
    if let Unary(UnaryOp::Not, value) = &mut **inner {
      if value.is_boolean() {
        *e = std::mem::replace(&mut **value, Nil);
        return true;
      }
    }
  }
  // SELF caches the receiver before lookup. A captured local could
  // be rebound by __index before a dot call loads its first argument.
  if let Call(f, args, call_base) = e {
    if let Some((receiver, method)) = method_call(f, args.first(), pins, constants, optimization) {
      *e = Method(
        Box::new(receiver),
        method.into(),
        args.drain(1..).collect(),
        *call_base,
      );
      return true;
    }
  }
  changed
}

// TEST absorbs the outermost NOT on its operand. A NOT instruction
// retained under that test must still have an outer negation after
// pushing the inversion through the expression.
fn can_invert_terms(expr: &Expr, optimization: OptimizationLevel) -> bool {
  let Binary("and" | "or", first, rest, _) = expr else {
    return false;
  };
  if rest.negations_needed() != 0 {
    return false;
  }
  match &**first {
    Unary(UnaryOp::MaterializedNot, _) => true,
    Unary(UnaryOp::Not, operand) if optimization == OptimizationLevel::Roundtrip => {
      !matches!(**operand, Unary(UnaryOp::MaterializedNot, _))
    }
    _ => first.negations_needed() == 0,
  }
}

// TEST consumes a syntactic NOT. A double conversion around a short
// circuit can hide the NOT instruction the VM executed before TEST.
// Move one negation to both operands only when that instruction exists.
fn preserve_tested_operand(expr: &mut Expr) -> bool {
  if let Unary(UnaryOp::MaterializedNot, second) = expr {
    let Unary(UnaryOp::MaterializedNot, terms) = &mut **second else {
      return false;
    };
    let Binary(op @ ("and" | "or"), left, right, None) = &mut **terms else {
      return false;
    };
    if !matches!(**left, Unary(UnaryOp::MaterializedNot, _)) {
      return false;
    }
    let opposite = if *op == "and" { "or" } else { "and" };
    let first = negate(std::mem::replace(&mut **left, Nil));
    let last = Unary(
      UnaryOp::MaterializedNot,
      std::mem::replace(right, Box::new(Nil)),
    );
    **second = crate::ir::binary(opposite, first, last);
    return true;
  }

  let Binary(op @ ("and" | "or"), left, right, None) = expr else {
    return false;
  };
  // Recreate the negated test that consumed the first operand.
  if matches!(**left, Unary(UnaryOp::MaterializedNot, _)) && right.negations_needed() == 0 {
    let original = invert_guard(std::mem::replace(expr, Nil));
    *expr = Unary(UnaryOp::Not, Box::new(original));
    return true;
  }
  // A literal on the first edge must remain the tested operand. An
  // outer NOT leaves the last operand's NOT in the emitted code.
  let (Unary(UnaryOp::Not, first), Unary(UnaryOp::MaterializedNot, last)) =
    (&mut **left, &mut **right)
  else {
    return false;
  };
  if !matches!(**first, K(_) | Bool(_) | Nil) {
    return false;
  }
  let original = crate::ir::binary(
    if *op == "or" { "and" } else { "or" },
    std::mem::replace(&mut **first, Nil),
    std::mem::replace(&mut **last, Nil),
  );
  *expr = Unary(UnaryOp::Not, Box::new(original));
  true
}

fn method_call<'a>(
  callee: &Expr,
  first: Option<&Expr>,
  pins: Live,
  constants: &'a [Constant],
  optimization: OptimizationLevel,
) -> Option<(Expr, &'a str)> {
  let Field(base, key) = callee else {
    return None;
  };
  let K(i) = **key else { return None };
  let receiver = base.common_binding(first?)?;
  let slot = match receiver {
    Reg(r) => r,
    RetainedLocal(r) if optimization == OptimizationLevel::Readable => r,
    _ => return None,
  };
  if pins.contains(slot) {
    return None;
  }
  let name = crate::dialect::portable_identifier(constants.get(i)?.as_string()?)?;
  Some((receiver, name))
}
