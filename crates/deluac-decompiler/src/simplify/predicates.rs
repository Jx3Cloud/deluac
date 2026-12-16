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
    let (a, first) = outcomes(left, constants)?;
    let (b, next) = outcomes(right, constants)?;
    let binding = a.common_binding(b)?;
    let results: [TestValue; 4] = std::array::from_fn(|i| {
      if first[i].truth() == and {
        next[i]
      } else {
        first[i]
      }
    });
    let matches = |candidate: [TestValue; 4]| {
      results.into_iter().zip(candidate).all(|(a, b)| {
        let exact = if a.truth() { self.truthy } else { self.falsy };
        a == b || !exact && a.truth() == b.truth()
      })
    };
    if matches(INPUTS) {
      return Some(binding);
    }
    for v in [TestValue::Bool(false), TestValue::Bool(true)] {
      if matches([v; 4]) {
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

// Comparing with nil or a boolean cannot dispatch __eq. These four
// inputs distinguish every possible result of those tests. The last
// stands for the original value, including zero, strings, tables and NaN.
// Never compare two unknown values, or assume field reads are stable.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TestValue {
  Nil,
  Bool(bool),
  Other,
}

const INPUTS: [TestValue; 4] = [
  TestValue::Nil,
  TestValue::Bool(false),
  TestValue::Bool(true),
  TestValue::Other,
];

impl TestValue {
  fn truth(self) -> bool {
    matches!(self, Self::Bool(true) | Self::Other)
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

fn outcomes<'a>(expr: &'a Expr, constants: &[Constant]) -> Option<(&'a Expr, [TestValue; 4])> {
  match expr {
    Reg(_) | RetainedLocal(_) | Up(_) => Some((expr, INPUTS)),
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) => {
      let (binding, values) = outcomes(inner, constants)?;
      Some((binding, values.map(|v| TestValue::Bool(!v.truth()))))
    }
    Binary(op @ ("==" | "~="), a, b, _) => {
      let (value, literal) = if let Some(k) = TestValue::literal(b, constants) {
        (a, k)
      } else {
        (b, TestValue::literal(a, constants)?)
      };
      let (binding, values) = outcomes(value, constants)?;
      Some((
        binding,
        values.map(|v| TestValue::Bool((v == literal) == (*op == "=="))),
      ))
    }
    _ => None,
  }
}
