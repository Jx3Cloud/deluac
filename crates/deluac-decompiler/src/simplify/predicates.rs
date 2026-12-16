//! Simplify repeated tests of one binding. A short circuit observes the
//! exact value of its left operand only on the edge that skips the right.

use crate::func::Constant;
use crate::ir::{boolean, invert_guard, negate, Expr, Stmt, UnaryOp};
use Expr::*;

#[derive(Clone, Copy)]
struct Needed {
  truthy: bool,
  falsy: bool,
}

const VALUE: Needed = Needed {
  truthy: true,
  falsy: true,
};
const TEST: Needed = Needed {
  truthy: false,
  falsy: false,
};

pub(super) fn simplify(stmt: &mut Stmt, constants: &[Constant]) {
  match stmt {
    Stmt::If(test, ..) | Stmt::While(_, test, ..) | Stmt::Repeat(_, test, ..) => {
      TEST.fold(&mut test.expr, constants)
    }
    Stmt::ElseIf(arms, _) => {
      for (test, _) in arms {
        TEST.fold(&mut test.expr, constants);
      }
    }
    _ => super::operands(stmt, |e| VALUE.fold(e, constants)),
  }
}

impl Needed {
  fn fold(self, expr: &mut Expr, constants: &[Constant]) {
    match expr {
      Binary(op @ ("and" | "or"), left, right, _) => {
        let and = *op == "and";
        let skipped = Self {
          truthy: self.truthy && !and,
          falsy: self.falsy && and,
        };
        skipped.fold(left, constants);
        self.fold(right, constants);
        // Neither `x or (x and f())` nor `x and (x or f())` reaches the call.
        if let Binary(other @ ("and" | "or"), first, _, _) = right.as_ref() {
          if op != other {
            if let Some(binding) = left.common_binding(first) {
              *expr = binding;
              return;
            }
          }
        }
        if let Some(simple) = self.combine(and, left, right, constants) {
          *expr = simple;
        }
      }
      Unary(UnaryOp::Not | UnaryOp::MaterializedNot, value) => {
        TEST.fold(value, constants);
        let truth_only = !self.truthy && !self.falsy;
        match &mut **value {
          Nil | Bool(_) => *expr = Bool(!matches!(**value, Bool(true))),
          Binary("==" | "~=", ..) => *expr = negate(std::mem::replace(value, Nil)),
          Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner)
            if truth_only || inner.is_boolean() =>
          {
            *expr = std::mem::replace(inner, Nil);
          }
          terms @ Binary("and" | "or", ..) if terms.negations_needed() <= 1 => {
            // Cancelling a NOT can expose a non-boolean operand. A
            // value-producing context must still return a boolean.
            let inverse = invert_guard(terms.clone());
            if truth_only || inverse.is_boolean() {
              *expr = inverse;
            }
          }
          _ => {}
        }
      }
      _ => expr.for_each_operand(|child| VALUE.fold(child, constants)),
    }
  }

  fn combine(self, and: bool, left: &Expr, right: &Expr, constants: &[Constant]) -> Option<Expr> {
    let mut inputs = Inputs::new(constants);
    let (a, first) = inputs.outcomes(left)?;
    let (b, next) = inputs.outcomes(right)?;
    let binding = a.common_binding(b)?;
    let results: Outcomes = std::array::from_fn(|i| {
      if first[i].truth() == and {
        next[i]
      } else {
        first[i]
      }
    });
    let matches = |candidate: Outcomes| {
      results.into_iter().zip(candidate).all(|(a, b)| {
        let exact = if a.truth() { self.truthy } else { self.falsy };
        a == b || !exact && a.truth() == b.truth()
      })
    };
    if matches(INPUTS) {
      return Some(binding);
    }
    for v in [TestValue::Bool(false), TestValue::Bool(true)] {
      if matches([v; INPUTS.len()]) {
        return Some(Bool(v.truth()));
      }
    }
    if matches(INPUTS.map(|v| TestValue::Bool(!v.truth()))) {
      return Some(negate(binding));
    }
    if matches(INPUTS.map(|v| TestValue::Bool(v.truth()))) {
      return Some(boolean(binding));
    }
    // A surviving comparison must keep any requirement to read the
    // existing local, even when the other test used a plain register.
    if binding == *a && matches(first) {
      return Some(left.clone());
    }
    if binding == *b && matches(next) {
      return Some(right.clone());
    }
    None
  }
}

// For a branch that supplies one result, compare the selected value
// on every input. A guard can make a repeated predicate redundant,
// even if the guard alone would not give the right boolean result.
pub(super) fn choice<'a>(
  test: &'a Expr,
  yes: &'a Expr,
  no: &'a Expr,
  constants: &[Constant],
) -> Option<Expr> {
  let mut inputs = Inputs::new(constants);
  let (source, condition) = inputs.outcomes(test)?;
  let mut arm = |value: &'a Expr| {
    if let Some(v) = TestValue::literal(value, constants) {
      return Some((source, [v; INPUTS.len()]));
    }
    inputs.outcomes(value)
  };
  let (a, first) = arm(yes)?;
  let (b, other) = arm(no)?;
  let binding = source.common_binding(a)?.common_binding(b)?;
  let selected: Outcomes = std::array::from_fn(|i| {
    if condition[i].truth() {
      first[i]
    } else {
      other[i]
    }
  });
  if selected == INPUTS {
    return Some(binding);
  }
  for (input, expr, result) in [(source, test, condition), (a, yes, first), (b, no, other)] {
    if *input == binding && selected == result {
      return Some(expr.clone());
    }
  }
  if let TestValue::Bool(v) = selected[0] {
    if selected.iter().all(|r| *r == TestValue::Bool(v)) {
      return Some(Bool(v));
    }
  }
  None
}

// Primitive literal comparisons cannot dispatch __eq. Distinguish
// nil, both booleans and any other value. One extra case covers values
// equal to the same numeric or string literal on either side. It still
// means the original input, including its numeric subtype and sign.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TestValue {
  Nil,
  Bool(bool),
  Equal,
  Other,
}

type Outcomes = [TestValue; 5];

const INPUTS: Outcomes = [
  TestValue::Nil,
  TestValue::Bool(false),
  TestValue::Bool(true),
  TestValue::Equal,
  TestValue::Other,
];

impl TestValue {
  fn truth(self) -> bool {
    !matches!(self, Self::Nil | Self::Bool(false))
  }

  pub(super) fn literal(expr: &Expr, constants: &[Constant]) -> Option<Self> {
    Some(match expr {
      Nil => Self::Nil,
      Bool(b) => Self::Bool(*b),
      K(i) => match constants.get(*i)? {
        Constant::Nil => Self::Nil,
        Constant::Bool(b) => Self::Bool(*b),
        _ => return None,
      },
      _ => return None,
    })
  }
}

// Compare one distinct numeric or string literal at a time. Two
// immediate operands can occupy different slots after normalization.
struct Inputs<'a> {
  constants: &'a [Constant],
  compared: Option<&'a Constant>,
}

impl<'a> Inputs<'a> {
  fn new(constants: &'a [Constant]) -> Self {
    Self {
      constants,
      compared: None,
    }
  }

  fn comparison(&mut self, expr: &Expr) -> Option<TestValue> {
    if let K(i) = expr {
      let k = self.constants.get(*i)?;
      if k.is_truthy_literal() {
        return (*self.compared.get_or_insert(k) == k).then_some(TestValue::Equal);
      }
    }
    TestValue::literal(expr, self.constants)
  }

  fn outcomes<'e>(&mut self, expr: &'e Expr) -> Option<(&'e Expr, Outcomes)> {
    match expr {
      Reg(_) | RetainedLocal(_) | Up(_) => Some((expr, INPUTS)),
      Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) => {
        let (binding, values) = self.outcomes(inner)?;
        Some((binding, values.map(|v| TestValue::Bool(!v.truth()))))
      }
      Binary(op @ ("==" | "~="), a, b, _) => {
        let (value, literal) = if let Some(k) = self.comparison(b) {
          (a, k)
        } else {
          (b, self.comparison(a)?)
        };
        let (binding, values) = self.outcomes(value)?;
        Some((
          binding,
          values.map(|v| TestValue::Bool((v == literal) == (*op == "=="))),
        ))
      }
      _ => None,
    }
  }
}
