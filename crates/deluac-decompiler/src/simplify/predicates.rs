//! Simplify repeated tests of one binding. A short circuit observes the
//! exact value of its left operand only on the edge that skips the right.

use crate::func::Constant;
use crate::ir::{boolean, invert_guard, negate, Expr, Stmt, UnaryOp};
use crate::registers::Registers;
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

pub(super) fn simplify_test(expr: &mut Expr, constants: &[Constant]) {
  TEST.fold(expr, constants)
}

// If the left side is already boolean, only the last operand needs
// conversion. Moving a conversion onto the left can overwrite a slot
// before a lookup on the right has had a chance to observe it.
fn boolean_result(mut value: Expr) -> Expr {
  if let Binary("and" | "or", left, right, _) = &mut value {
    if left.is_boolean() && !right.is_boolean() {
      **right = boolean(std::mem::replace(right, Nil));
      return value;
    }
  }
  boolean(value)
}

pub(super) fn simplify(stmt: &mut Stmt, constants: &[Constant], retained: Registers) {
  match stmt {
    // Assigning a double negation to an existing local can use an extra
    // temporary. Keep the final operation in place and simplify its inputs.
    Stmt::Set(to, values)
      if matches!(to.as_slice(), [Reg(r) | RetainedLocal(r)] if retained.contains(*r))
        && values.len() == 1 =>
    {
      values[0].for_each_operand(|child| VALUE.fold(child, constants))
    }
    Stmt::If(..) | Stmt::While(..) | Stmt::Repeat(..) | Stmt::ElseIf(..) => {}
    _ => super::operands(stmt, |e| VALUE.fold(e, constants)),
  }
}

impl Needed {
  fn observes(self, truth: bool) -> bool {
    if truth {
      self.truthy
    } else {
      self.falsy
    }
  }

  fn fold(self, expr: &mut Expr, constants: &[Constant]) {
    // A layout retry still carries the literal results of a comparison.
    // Normalize them here too, after the expression has its final uses.
    super::expressions::simplify_boolean(expr, constants);
    let truth_only = !self.truthy && !self.falsy;
    if truth_only {
      if let Unary(op @ UnaryOp::MaterializedNot, _) = expr {
        *op = UnaryOp::Not;
      }
    }
    match expr {
      Binary(op @ ("and" | "or"), left, right, _) => {
        let and = *op == "and";
        let skipped = Self {
          truthy: self.truthy && !and,
          falsy: self.falsy && and,
        };
        skipped.fold(left, constants);
        self.fold(right, constants);
        // The right operand of "and" runs only on the truthy path.
        // If that path is tested again, a truthy literal need not replace
        // the original value. The falsy path of "or" works symmetrically.
        if !self.observes(and) && right.inert() && right.truth(constants) == Some(and) {
          *expr = std::mem::replace(left, Nil);
          return;
        }
        // Neither `x or (x and f())` nor `x and (x or f())` reaches the call.
        if let Binary(other @ ("and" | "or"), first, _, _) = right.as_ref() {
          if op != other {
            if let Some(binding) = left.common_binding(first) {
              *expr = binding;
              return;
            }
          }
        }
        // Folding the left operand can expose a boolean, as in
        // "(not x or false) and true".
        if let Some(simple) = self.combine(and, left, right, constants) {
          *expr = simple;
        } else {
          super::expressions::simplify_boolean(expr, constants);
        }
      }
      Unary(UnaryOp::Not | UnaryOp::MaterializedNot, value) => {
        TEST.fold(value, constants);
        match &mut **value {
          Nil | Bool(_) => *expr = Bool(!matches!(**value, Bool(true))),
          Binary("==" | "~=", ..) => *expr = negate(std::mem::replace(value, Nil)),
          Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) => {
            if truth_only || inner.is_boolean() {
              *expr = std::mem::replace(inner, Nil);
            } else if matches!(**inner, Binary("and" | "or", ..)) {
              *expr = boolean_result(std::mem::replace(inner, Nil));
            }
          }
          terms @ Binary("and" | "or", ..) if terms.negations_needed() <= 1 => {
            // Cancelling a NOT can expose a non-boolean operand. A
            // value-producing context must still return a boolean.
            let inverse = invert_guard(terms.clone());
            if truth_only || inverse.is_boolean() {
              *expr = inverse;
            } else if terms.negations_needed() == 0 {
              *expr = boolean_result(inverse);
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
        let exact = self.observes(a.truth());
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
#[derive(Clone, Copy)]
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

// When both tests had to succeed (or both had to fail), the last
// operand ran immediately before the branch. Earlier operands could
// have been invalidated by calls or metamethods in that operand.
fn final_test(mut expr: &Expr, mut taken: bool) -> (&Expr, bool) {
  loop {
    match expr {
      Unary(UnaryOp::Not | UnaryOp::MaterializedNot, arg) => {
        expr = arg;
        taken = !taken;
      }
      Binary(op @ ("and" | "or"), _, last, _) if (*op == "and") == taken => expr = last,
      _ => return (expr, taken),
    }
  }
}

// Use only the leading operand. An earlier call, table read, or
// even another result in a return list can change a captured binding.
pub(super) fn refine(
  test: &Expr,
  taken: bool,
  expr: &mut Expr,
  truth_only: bool,
  constants: &[Constant],
) {
  let (test, taken) = final_test(test, taken);
  let mut inputs = Inputs::new(constants);
  let Some((source, condition)) = inputs.outcomes(test) else {
    return;
  };
  let known = |term: &Expr| {
    let mut terms = inputs;
    let (binding, outcomes) = terms.outcomes(term)?;
    source.common_binding(binding)?;
    let mut remaining = condition
      .into_iter()
      .zip(outcomes)
      .filter_map(|(guard, value)| (guard.truth() == taken).then_some(value.truth()));
    let first = remaining.next()?;
    remaining.all(|value| value == first).then_some(first)
  };
  // A skipped operand can supply a value, including nil or false.
  // Preserve that value when the result escapes a truth context.
  while let Binary(op @ ("and" | "or"), left, right, _) = expr {
    let Some(truth) = known(left) else {
      return;
    };
    let selected = if truth == (*op == "and") { right } else { left };
    *expr = std::mem::replace(selected, Nil);
  }
  if truth_only || expr.is_boolean() {
    if let Some(v) = known(expr) {
      *expr = Bool(v);
    }
  }
}
