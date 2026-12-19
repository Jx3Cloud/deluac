//! Select a single value on each path without changing Lua truthiness.

use super::NormalizeTest;
use crate::func::Constant;
use crate::ir::{binary, boolean, invert_guard, negate, Expr, UnaryOp};
use crate::pass::Transform;
use crate::source::OptimizationLevel;
use Expr::*;

pub(super) fn retained_value(
  test: &Expr,
  yes: &Expr,
  no: &Expr,
  level: OptimizationLevel,
) -> Option<Expr> {
  // TESTSET can copy the tested register into the result on one edge.
  // A Lua short-circuit expression returns that exact value on the same edge.
  let (tested, truthy, falsy) = match test {
    Unary(UnaryOp::Not, e) => (&**e, no, yes),
    _ => (test, yes, no),
  };
  let binding = |value: &Expr| {
    if level == OptimizationLevel::Readable {
      value.common_binding(tested)
    } else {
      (matches!(tested, Reg(_) | RetainedLocal(_)) && value == tested).then(|| tested.clone())
    }
  };
  if let Some(local) = binding(truthy) {
    return Some(binary("or", local, falsy.clone()));
  }
  Some(binary("and", binding(falsy)?, truthy.clone()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ChoiceSite {
  RoundtripAssignment,
  Assignment,
  Return,
  ElseIf,
}

pub(super) fn readable_choice(
  test: &Expr,
  yes: &Expr,
  no: &Expr,
  constants: &[Constant],
  site: ChoiceSite,
) -> Option<Expr> {
  if yes == no {
    // The condition can still have effects. Move the shared action
    // after it once the setup of the condition has been recovered.
    return None;
  }
  if let Some(binding) = test.selected_binding(yes, no, constants) {
    return Some(binding);
  }
  if let Some(value) = crate::simplify::predicates::choice(test, yes, no, constants) {
    return Some(value);
  }
  if let Some(value) = boolean_choice(test, yes, no, site) {
    return Some(value);
  }
  // Keep all cases of a multi-way dispatcher at the same level.
  if site == ChoiceSite::ElseIf {
    return None;
  }
  literal_choice(test, yes, no, constants)
}

// A literal boolean is the result on the short-circuit edge. If the
// guard can produce other values, converting it is observable.
pub(super) fn boolean_choice(test: &Expr, yes: &Expr, no: &Expr, site: ChoiceSite) -> Option<Expr> {
  let (op, positive, value) = match (yes, no) {
    (Bool(a), Bool(b)) if a != b => {
      return Some(boolean(if *a {
        test.clone()
      } else {
        negate(test.clone())
      }))
    }
    (Bool(_), Bool(_)) => return None,
    (Bool(true), rhs) => ("or", true, rhs),
    (Bool(false), rhs) => ("and", false, rhs),
    (rhs, Bool(true)) => ("or", false, rhs),
    (rhs, Bool(false)) => ("and", true, rhs),
    _ => return None,
  };
  if site != ChoiceSite::RoundtripAssignment {
    // "not x and nil" can hide the distinction between false and nil.
    if matches!(value, Nil) {
      return None;
    }
    let mut guard = if positive {
      test.clone()
    } else {
      test.clone().inverted_test()
    };
    if guard.is_boolean() {
      return Some(binary(op, guard, value.clone()));
    }
    // Prefer a return guard to introducing a double negation. A
    // boolean assignment can instead convert the whole expression
    // once, preserving a single initializer or constructor field.
    if site != ChoiceSite::Assignment || !value.is_boolean() {
      return None;
    }
    let mut rhs = value.clone();
    let normalize = NormalizeTest { readable: true };
    normalize.apply(&mut guard);
    normalize.apply(&mut rhs);
    return Some(boolean(binary(op, guard, rhs)));
  }
  // Two NOTs on the final value and a boolean on the bypass edge
  // can express one conversion around the entire logical expression.
  // Preserve any earlier NOT that the VM executed before its test.
  if let Unary(UnaryOp::MaterializedNot, inner) = value {
    if let Unary(UnaryOp::MaterializedNot, operand) = inner.as_ref() {
      let guard = if positive {
        test.clone()
      } else {
        invert_guard(test.clone())
      };
      let expression = binary(op, guard, operand.as_ref().clone());
      return Some(Unary(
        UnaryOp::MaterializedNot,
        Box::new(Unary(UnaryOp::MaterializedNot, Box::new(expression))),
      ));
    }
  }
  let guard = if positive {
    test.clone()
  } else {
    negate(test.clone())
  };
  // The bypass edge loads a boolean, but a plain TEST on the first
  // operand has no preceding NOT. Negating the whole short circuit
  // keeps that TEST and the single NOT on the evaluated edge.
  if !guard.is_boolean() {
    if let Unary(UnaryOp::MaterializedNot, inner) = value {
      let opposite = if op == "and" { "or" } else { "and" };
      return Some(negate(binary(
        opposite,
        negate(guard),
        inner.as_ref().clone(),
      )));
    }
  }
  Some(binary(op, boolean(guard), value.clone()))
}

// A defaulted local always yields a truthy value if its fallback is
// truthy. Reading the local does not need a new operand above the slot.
pub(super) fn defaulted_local(value: &Expr, constants: &[Constant]) -> bool {
  matches!(value, Binary("or", first, last, None)
    if matches!(**first, Reg(_) | RetainedLocal(_))
      && last.inert() && last.truth(constants) == Some(true))
}

// Only make a two-way selection when the chosen value cannot fall
// through to the fallback. In Lua, zero and the empty string are truthy.
fn literal_choice(test: &Expr, yes: &Expr, no: &Expr, constants: &[Constant]) -> Option<Expr> {
  let literal = |e: &Expr| match e {
    K(i) => constants
      .get(*i)
      .is_some_and(|k| !matches!(k, Constant::Nil | Constant::Bool(_))),
    _ => false,
  };
  // A missing result needs an explicit nil fallback. The test may
  // have evaluated to false.
  let selects = |value: &Expr, other: &Expr| {
    if matches!((value, other), (Bool(true), Nil)) {
      return true;
    }
    (literal(value) || defaulted_local(value, constants))
      && (literal(other) || matches!(other, Reg(_) | RetainedLocal(_) | Up(_) | Bool(false) | Nil))
  };
  let (test, value, other) = match test {
    Unary(UnaryOp::Not, inner) if selects(no, yes) => (&**inner, no, yes),
    _ if selects(yes, no) => (test, yes, no),
    _ => return None,
  };
  let selected = if matches!(value, Bool(true)) {
    // Lua 5.1.2 can jump past the true literal in (a or b) and true
    // or nil, returning a itself. Convert the entire test first.
    boolean(test.clone())
  } else {
    binary("and", test.clone(), value.clone())
  };
  Some(binary("or", selected, other.clone()))
}
