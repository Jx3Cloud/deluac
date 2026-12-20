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
  pub(crate) fn common_binding(&self, other: &Expr) -> Option<Expr> {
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

  // These tests cannot invoke Lua, and a callback cannot overwrite
  // the locals in `stable`. A field, global or upvalue can change.
  pub(super) fn stable_with(&self, stable: Live) -> bool {
    match self {
      Reg(r) | RetainedLocal(r) => stable.contains(*r),
      K(_) | Bool(_) | Nil => true,
      Unary(UnaryOp::Not, v) => v.stable_with(stable),
      _ => self
        .comparison_operand()
        .is_some_and(|v| v.stable_with(stable)),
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
  simplify_operand(e, pins, constants, optimization, Live::EMPTY)
}

pub(super) fn simplify_operand(
  e: &mut Expr,
  pins: Live,
  constants: &[Constant],
  optimization: OptimizationLevel,
  method_bases: Live,
) -> bool {
  let mut changed = false;
  e.for_each_operand(|child| {
    changed |= simplify_operand(child, pins, constants, optimization, method_bases)
  });
  if optimization == OptimizationLevel::Readable
    && (preserve_literal_test(e) || simplify_boolean(e, constants))
  {
    return true;
  }
  if let Binary(op @ ("and" | "or"), left, right, _) = e {
    if optimization == OptimizationLevel::Readable {
      // Repeated binding tests can be folded after the complete
      // statement identifies the result's use and any temporary.
      if let Some(truth) = left.truth(constants) {
        // A truthy constructor can still evaluate fields with side effects.
        // Discard the tested operand only when its evaluation is inert.
        if truth == (*op == "and") && left.inert() && !matches!(**right, Spread(_)) {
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
    let cache = optimization == OptimizationLevel::Readable && method_bases.contains(*call_base);
    if let Some((receiver, method)) = method_call(f, args.first(), pins, constants, cache) {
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
  fn tested(value: &Expr, optimization: OptimizationLevel) -> bool {
    match value {
      Unary(UnaryOp::MaterializedNot, _) => true,
      Unary(UnaryOp::Not, operand) if optimization == OptimizationLevel::Roundtrip => {
        !matches!(**operand, Unary(UnaryOp::MaterializedNot, _))
      }
      // Every operand of the prefix feeds a test. A nested NOT can
      // therefore need the same extra negation as a direct operand.
      Binary("and" | "or", a, b, _) if optimization == OptimizationLevel::Roundtrip => {
        tested(a, optimization) && tested(b, optimization)
      }
      _ => value.negations_needed() == 0,
    }
  }
  tested(first, optimization)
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

  let Binary("and" | "or", left, right, None) = expr else {
    return false;
  };
  // Recreate the negated test that consumed the first operand.
  if matches!(**left, Unary(UnaryOp::MaterializedNot, _)) && right.negations_needed() == 0 {
    let original = invert_guard(std::mem::replace(expr, Nil));
    *expr = Unary(UnaryOp::Not, Box::new(original));
    return true;
  }
  preserve_literal_test(expr)
}

pub(super) fn preserve_literal_test(expr: &mut Expr) -> bool {
  let Binary("and" | "or", left, right, None) = expr else {
    return false;
  };
  // A literal on the first edge must remain the tested operand.
  // Moving NOT inside the prefix can change a jump into a TESTSET
  // that returns a non-boolean value on Lua 5.1.2.
  let Unary(UnaryOp::Not, first) = &**left else {
    return false;
  };
  let mut tail = first.as_ref();
  while let Binary("and" | "or", _, last, _) = tail {
    tail = last;
  }
  if !matches!(tail, K(_) | Bool(_) | Nil) || !right.is_boolean() {
    return false;
  }
  let mut last = right.as_mut();
  while let Binary("and" | "or", _, next, _) = last {
    last = next;
  }
  match last {
    Unary(op @ UnaryOp::MaterializedNot, _) => *op = UnaryOp::Not,
    Unary(UnaryOp::Not, _) if matches!(**first, Binary("and" | "or", ..)) => {}
    _ => return false,
  }
  let original = invert_guard(std::mem::replace(expr, Nil));
  *expr = Unary(UnaryOp::Not, Box::new(original));
  true
}

fn method_call<'a>(
  callee: &Expr,
  first: Option<&Expr>,
  pins: Live,
  constants: &'a [Constant],
  allow_cache: bool,
) -> Option<(Expr, &'a str)> {
  let Field(base, key) = callee else {
    return None;
  };
  let K(i) = **key else { return None };
  let receiver = base.common_binding(first?)?;
  let slot = match receiver {
    Reg(r) => r,
    RetainedLocal(r) if allow_cache => r,
    _ => return None,
  };
  if pins.contains(slot) {
    return None;
  }
  let name = crate::dialect::portable_identifier(constants.get(i)?.as_string()?)?;
  Some((receiver, name))
}
