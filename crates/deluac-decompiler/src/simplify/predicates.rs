//! Simplify repeated tests of one binding. A short circuit observes the
//! exact value of its left operand only on the edge that skips the right.

use crate::func::Constant;
use crate::ir::{boolean, invert_guard, negate, Expr, Stmt, UnaryOp};
use crate::registers::Registers;
use Expr::*;

mod factoring;
pub(super) mod literal_jumps;

#[derive(Clone, Copy)]
struct Needed {
  truthy: bool,
  falsy: bool,
  frame: Option<usize>,
  stable: Registers,
}

const VALUE: Needed = Needed {
  truthy: true,
  falsy: true,
  frame: None,
  stable: Registers::EMPTY,
};
const TEST: Needed = Needed {
  truthy: false,
  falsy: false,
  frame: None,
  stable: Registers::EMPTY,
};

pub(super) fn simplify_test(
  expr: &mut Expr,
  constants: &[Constant],
  frame: Option<usize>,
  stable: Registers,
) {
  Needed {
    frame,
    stable,
    ..TEST
  }
  .fold(expr, constants);
  if super::choices::discardable(expr) {
    if let Some(v) = fixed_truth(expr, constants) {
      *expr = Bool(v)
    }
  }
}

// After two branches become one condition, both operands have already
// been simplified. Only compare their outcomes at the new join.
pub(super) fn joined_test(
  expr: &Expr,
  constants: &[Constant],
  frame: Option<usize>,
  stable: Registers,
) -> Option<Expr> {
  let Binary(op @ ("and" | "or"), left, right, _) = expr else {
    return None;
  };
  let and = *op == "and";
  if frame.is_none()
    && Guard::new(left, and, constants).known(right, GuardUse::Rewrite) == Some(and)
  {
    return Some((**left).clone());
  }
  Needed {
    frame,
    stable,
    ..TEST
  }
  .combine(and, left, right, constants)
}

// Even a call in an unreachable operand can reserve the highest slot.
// Shrinking the frame lets a later metamethod reuse it sooner.
pub(super) fn reaches_top(expr: &Expr, top: usize) -> bool {
  let reaches = |e: &Expr| reaches_top(e, top);
  match expr {
    Call(f, args, base) | Method(f, _, args, base) => {
      let extra = if matches!(expr, Method(..)) { 2 } else { 1 };
      base + args.len() + extra >= top || reaches(f) || args.iter().any(reaches)
    }
    Table { base, fields, .. } => !fields.is_empty() || base + 1 >= top,
    Unary(_, v) | SingleResult(v) | Spread(v) => reaches(v),
    // The RHS of a comparison can occupy the slot above the LHS.
    // Both values then stay in the frame until the comparison runs.
    Binary("==" | "~=" | "<" | ">" | "<=" | ">=", a, b, _) if !a.inert() && !b.inert() => true,
    Field(a, b) | Binary(_, a, b, _) => reaches(a) || reaches(b),
    _ => false,
  }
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

// Both sides have to produce booleans. Removing just one conversion
// in a value context could return the original object, or nil.
fn uncast(expr: &mut Expr) -> Option<&mut Expr> {
  let Unary(UnaryOp::Not | UnaryOp::MaterializedNot, first) = expr else {
    return None;
  };
  let Unary(UnaryOp::Not | UnaryOp::MaterializedNot, value) = &mut **first else {
    return None;
  };
  Some(value)
}

// The last operand can determine the truth of a short circuit without
// determining its value. For instance, `x and false` may return nil.
// If the next term cannot run, keep the entire expression that produced it.
pub(crate) fn fixed_truth(value: &Expr, constants: &[Constant]) -> Option<bool> {
  match value {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, v) => Some(!fixed_truth(v, constants)?),
    Binary(op @ ("and" | "or"), head, last, _) => {
      let pass = *op == "and";
      if head.truth(constants) == Some(!pass) {
        return Some(!pass);
      }
      let truth = fixed_truth(last, constants).or_else(|| {
        let mut operand = last.as_ref();
        while let Binary(op @ ("and" | "or"), first, lit, _) = operand {
          if lit.inert() && lit.truth(constants) == Some(*op == "and") {
            operand = first;
          } else {
            break;
          }
        }
        Guard::new(head, pass, constants).known(operand, GuardUse::Outcome)
      })?;
      (truth != pass).then_some(!pass)
    }
    _ => value.truth(constants),
  }
}

// On the false edge, "x or false" already supplies the exact
// boolean. Dropping its literal instead can introduce a NOT that
// clears the slot above an existing local.
fn supplies_false(left: &mut Expr) -> bool {
  let Unary(UnaryOp::Not, inner) = left else {
    return false;
  };
  let Unary(UnaryOp::Not, value) = &mut **inner else {
    return false;
  };
  if !matches!(&**value, Binary("or", x, f, _)
    if matches!(**x, Reg(_) | RetainedLocal(_)) && matches!(**f, Bool(false)))
  {
    return false;
  }
  *left = std::mem::replace(&mut **value, Nil);
  true
}

pub(super) fn simplify(
  stmt: &mut Stmt,
  constants: &[Constant],
  retained: Registers,
  frame: Option<usize>,
  stable: Registers,
) {
  let value = Needed {
    frame,
    stable,
    ..VALUE
  };
  let operand = |e: &mut Expr| value.fold_operand(e, constants);
  match stmt {
    // Assigning a double negation to an existing local can use an extra
    // temporary. Keep the final operation in place and simplify its inputs.
    Stmt::Set(to, values)
      if matches!(to.as_slice(), [Reg(r) | RetainedLocal(r)] if retained.contains(*r))
        && values.len() == 1 =>
    {
      super::expressions::preserve_literal_test(&mut values[0]);
      if let Binary(op @ ("and" | "or"), left, right, _) = &mut values[0] {
        if !(frame.is_some() && *op == "and" && supplies_false(left)) {
          value.left_use(*op == "and").fold(left, constants);
        }
        operand(right);
        if value.skips(*op == "and", left, right, constants) {
          values[0] = std::mem::replace(left, Nil);
        }
      } else {
        values[0].for_each_operand(operand);
      }
    }
    // A fixed return list already fills the frame up to the last
    // result. Replacing a choice with a local still copies that local.
    Stmt::Return {
      values,
      site: Some(site),
    } if values.len() > 1 || frame.is_some_and(|top| site.base + 1 < top) => {
      values.iter_mut().for_each(|v| value.fold(v, constants))
    }
    Stmt::If(..) | Stmt::While(..) | Stmt::Repeat(..) | Stmt::ElseIf(..) => {}
    _ => super::operands(stmt, operand),
  }
}

impl Needed {
  // A conditional operand can occupy a temporary even when both paths
  // select one local. A bare reference can remove that slot entirely.
  fn fold_operand(self, expr: &mut Expr, constants: &[Constant]) {
    if self.frame.is_some()
      && matches!(
        expr,
        Binary("and" | "or", ..) | Unary(UnaryOp::Not | UnaryOp::MaterializedNot, _)
      )
    {
      let mut folded = expr.clone();
      self.fold(&mut folded, constants);
      if !folded.inert() {
        *expr = folded;
      }
    } else {
      self.fold(expr, constants);
    }
  }

  fn reserves(self, expr: &Expr) -> bool {
    self
      .frame
      .is_some_and(|top| matches!(expr, Varargs) || reaches_top(expr, top))
  }

  fn skips(self, and: bool, left: &Expr, right: &Expr, constants: &[Constant]) -> bool {
    fixed_truth(left, constants) == Some(!and)
      && !self.reserves(right)
      // In (literal or skipped) and lookup, the test can overwrite a
      // reference before the lookup. Lua omits it in literal and lookup.
      && !(self.frame.is_some() && !self.observes(!and) && matches!(left, K(_) | Nil))
  }

  fn left_use(self, and: bool) -> Self {
    Self {
      truthy: self.truthy && !and,
      falsy: self.falsy && and,
      ..self
    }
  }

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
    super::expressions::preserve_literal_test(expr);
    super::expressions::simplify_boolean(expr, constants);
    let truth_only = !self.truthy && !self.falsy;
    if truth_only {
      // The inner NOT wrote a temporary before the right operand ran.
      // The outer NOT only reversed the branch.
      if self.retains_negation(expr) {
        return;
      }
      if let Unary(op @ UnaryOp::MaterializedNot, _) = expr {
        *op = UnaryOp::Not;
      }
    }
    match expr {
      Binary(op @ ("and" | "or"), left, right, _) => {
        let and = *op == "and";
        // A tested false before a lookup can release an older
        // reference. When the fallback is inert the entire choice
        // can still be folded subject to the consumer's slot rules.
        let fallback = match &**right {
          RetainedInitializer(inner) => inner.as_ref(),
          value => value,
        };
        let writes_before_lookup = !and
          && self.frame.is_some()
          && !fallback.inert()
          && matches!(&**left, Binary("and", first, last, _)
            if matches!(**first, Bool(false)) && matches!(**last, Bool(_)));
        if !writes_before_lookup {
          self.left_use(and).fold(left, constants);
        }
        if matches!(**right, Binary("and" | "or", ..))
          || !self.observes(and) && matches!(**right, Reg(_) | RetainedLocal(_) | Up(_))
          || self.frame.is_none()
            && right.is_boolean()
            && matches!(**left, Binary("and" | "or", ..))
        {
          let mut guard = Guard::new(left, and, constants);
          if self.frame.is_none() {
            guard.stable = self.stable;
          }
          guard.refine(right, self);
        }
        self.fold(right, constants);
        if self.skips(and, left, right, constants) {
          *expr = std::mem::replace(left, Nil);
          return;
        }
        // The short-circuit path cannot supply an observable value
        // when this entire operand only determines the next branch.
        if self.frame.is_none()
          && !self.observes(!and)
          && right.truth(constants) == Some(!and)
          && right.inert()
          && left.callback_free()
        {
          *expr = Bool(!and);
          return;
        }
        if left.inert() && left.truth(constants) == Some(and) && !matches!(**right, Spread(_)) {
          *expr = std::mem::replace(right, Nil);
          return;
        }
        // The right operand of "and" runs only on the truthy path.
        // If that path is tested again, a truthy literal need not replace
        // the original value. The falsy path of "or" works symmetrically.
        // A strict boolean at the end of that chain already supplies
        // exactly true or false on this edge, even in a value context.
        let strict = matches!(&**left, Binary(prev, _, last, _) if prev == op && last.is_boolean());
        if (!self.observes(and) && right.inert() && right.truth(constants) == Some(and))
          || (strict && TestValue::literal(right, constants) == Some(TestValue::Bool(and)))
        {
          *expr = std::mem::replace(left, Nil);
          return;
        }
        if self.frame.is_none() {
          if let (Some(a), Some(b)) = (uncast(left), uncast(right)) {
            *expr = boolean(crate::ir::binary(
              op,
              std::mem::replace(a, Nil),
              std::mem::replace(b, Nil),
            ));
            return;
          }
        }
        // Short-circuit expressions can return either operand. Combine
        // the last two operands of a longer chain with the same rules.
        if let Binary(previous, first, last, _) = left.as_mut() {
          if op == previous {
            if let Some(simple) = self.combine(and, last, right, constants) {
              **left = std::mem::replace(first, Nil);
              **right = simple;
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
        simplify_test(value, constants, self.frame, self.stable);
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
      _ => {
        let operand = Needed {
          frame: self.frame,
          stable: self.stable,
          ..VALUE
        };
        expr.for_each_operand(|child| operand.fold_operand(child, constants));
      }
    }
  }

  fn retains_negation(self, expr: &Expr) -> bool {
    self.frame.is_some()
      && matches!(expr, Unary(UnaryOp::Not, inner)
      if matches!(**inner, Unary(UnaryOp::MaterializedNot, _)))
  }

  fn combine(self, and: bool, left: &Expr, right: &Expr, constants: &[Constant]) -> Option<Expr> {
    if self.retains_negation(left) || self.retains_negation(right) {
      return None;
    }
    if let Some(mut value) = self.factor(and, left, right) {
      // Factoring consumes at least one operand. The remaining pair
      // may now be a tautology or two reads of the same binding.
      if self.frame.is_none() && matches!(value, Binary("and" | "or", ..)) {
        self.fold(&mut value, constants);
      }
      return crate::render::fits_expression(&value).then_some(value);
    }
    let mut inputs = Inputs::new(constants);
    let mut outcomes = |e| {
      if self.frame.is_none() {
        inputs.alternatives(e)
      } else {
        inputs.outcomes(e)
      }
    };
    let (a, first) = outcomes(left)?;
    let (b, next) = outcomes(right)?;
    let binding = a.common_binding(b)?;
    let results = select(and, first, next);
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
    if (self.frame.is_none() || self.truthy && self.falsy)
      && matches(INPUTS.map(|v| TestValue::Bool(v.truth())))
    {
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
// nil, both booleans, a bounded set of numbers or strings and all
// other values. Each case still means the original input, including
// its numeric subtype and sign.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TestValue {
  Nil,
  Bool(bool),
  Literal(u8),
  Other,
}

const CLASS_LIMIT: usize = 4;
type Outcomes = [TestValue; 4 + CLASS_LIMIT];

const INPUTS: Outcomes = [
  TestValue::Nil,
  TestValue::Bool(false),
  TestValue::Bool(true),
  TestValue::Literal(0),
  TestValue::Literal(1),
  TestValue::Literal(2),
  TestValue::Literal(3),
  TestValue::Other,
];

fn select(and: bool, first: Outcomes, next: Outcomes) -> Outcomes {
  std::array::from_fn(|i| {
    if first[i].truth() == and {
      next[i]
    } else {
      first[i]
    }
  })
}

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

// Each class stands for all inputs equal to this literal. Short and
// long string tags can carry the same bytes. Numeric equality can
// depend on the layout, so leave ambiguous pairs separate in source.
fn same_class(a: &Constant, b: &Constant) -> Option<bool> {
  match (a, b) {
    (Constant::Integer(_), Constant::Number(_)) | (Constant::Number(_), Constant::Integer(_)) => {
      None
    }
    (Constant::Number(x), Constant::Number(y)) if *x == 0 || *y == 0 => {
      // Either sign bit can represent negative zero on a float build.
      (!matches!(x | y, 0x8000_0000 | 0x8000_0000_0000_0000)).then_some(x == y)
    }
    (Constant::String(bytes) | Constant::LongString(bytes), _) => {
      Some(b.as_string() == Some(bytes.as_slice()))
    }
    _ => Some(a == b),
  }
}

#[derive(Clone, Copy)]
struct Inputs<'a> {
  constants: &'a [Constant],
  classes: [Option<&'a Constant>; CLASS_LIMIT],
}

impl<'a> Inputs<'a> {
  fn new(constants: &'a [Constant]) -> Self {
    Self {
      constants,
      classes: [None; CLASS_LIMIT],
    }
  }

  fn comparison(&mut self, expr: &Expr) -> Option<TestValue> {
    if let K(i) = expr {
      let k = self.constants.get(*i)?;
      if k.is_truthy_literal() {
        for (i, slot) in self.classes.iter_mut().enumerate() {
          if same_class(slot.get_or_insert(k), k)? {
            return Some(TestValue::Literal(i as u8));
          }
        }
        return None;
      }
    }
    TestValue::literal(expr, self.constants)
  }

  // Both terms must describe the very same input. Preserve the
  // stronger binding if only one occurrence requires an existing local.
  fn alternatives<'e>(&mut self, expr: &'e Expr) -> Option<(&'e Expr, Outcomes)> {
    let Binary(op @ ("and" | "or"), left, right, None) = expr else {
      return self.outcomes(expr);
    };
    let (a, first) = self.alternatives(left)?;
    let (b, next) = self.alternatives(right)?;
    let binding = if a.common_binding(b)? == *a { a } else { b };
    Some((binding, select(*op == "and", first, next)))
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

// Track which inputs can still reach each elseif after the previous
// tests failed. Each stable local has its own set of possible values.
// An untracked comparison leaves a conservative superset.
pub(super) fn refine_alternatives<'e>(
  tests: impl Iterator<Item = &'e mut Expr>,
  constants: &[Constant],
  stable: Registers,
) {
  let mut remaining = std::collections::BTreeMap::new();
  for test in tests {
    let reads = test.reads();
    if reads.count() != 1 || reads & stable != reads {
      continue;
    }
    let Some(slot) = reads.iter().next() else {
      continue;
    };
    let (inputs, possible) = remaining
      .entry(slot)
      .or_insert_with(|| (Inputs::new(constants), [true; INPUTS.len()]));
    let mut next = *inputs;
    let Some((Reg(_) | RetainedLocal(_), values)) = next.alternatives(test) else {
      continue;
    };
    *inputs = next;
    let mut taken = false;
    let mut skipped = false;
    for (active, value) in possible.iter_mut().zip(values) {
      taken |= *active && value.truth();
      *active &= !value.truth();
      skipped |= *active;
    }
    if !taken || !skipped {
      *test = Bool(taken);
    }
    if !skipped {
      break;
    }
  }
}

// Compare direct predicates over the same local. A positive relation
// means they select the same arm for every input. A negative relation
// means that one always selects the opposite arm. Testing x and testing
// x == true differ for a truthy value such as 0.
pub(super) fn test_relation(a: &Expr, b: &Expr, constants: &[Constant]) -> Option<bool> {
  match (a, b) {
    (Unary(UnaryOp::Not, x), y) | (y, Unary(UnaryOp::Not, x)) => {
      Some(!test_relation(x, y, constants)?)
    }
    (Binary(op @ ("and" | "or"), x, y, None), Binary(other @ ("and" | "or"), p, q, None)) => {
      let same = op == other;
      (test_relation(x, p, constants)? == same && test_relation(y, q, constants)? == same)
        .then_some(same)
    }
    _ => {
      let mut inputs = Inputs::new(constants);
      let (x, left) = inputs.outcomes(a)?;
      let (y, right) = inputs.outcomes(b)?;
      if !matches!(x.common_binding(y)?, Reg(_) | RetainedLocal(_)) {
        return None;
      }
      let same = left[0].truth() == right[0].truth();
      left
        .into_iter()
        .zip(right)
        .all(|(a, b)| (a.truth() == b.truth()) == same)
        .then_some(same)
    }
  }
}

#[derive(Clone, Copy)]
enum GuardUse {
  Outcome,
  Rewrite,
}

// Work backwards from the last evaluated term. For an AND that passed,
// both inputs passed. For an OR that failed, both failed. Stop when a
// call or a metamethod could have changed the binding in question.
fn visit_tests(
  test: &Expr,
  taken: bool,
  purpose: GuardUse,
  visit: &mut impl FnMut(&Expr, bool) -> bool,
) -> bool {
  match test {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, arg) => visit_tests(arg, !taken, purpose, visit),
    Binary(op @ ("and" | "or"), left, right, _) if (*op == "and") == taken => {
      visit_tests(right, taken, purpose, visit) && visit_tests(left, taken, purpose, visit)
    }
    // A neutral operand cannot select this edge. Use that fact to
    // prove a fixed outcome, but keep the test that dispatches to a
    // value. A jump over the operand can share its result register.
    Binary("and" | "or", left, right, _)
      if matches!(purpose, GuardUse::Outcome) && super::choices::outcome(right) == Some(!taken) =>
    {
      visit_tests(left, taken, purpose, visit)
    }
    _ => visit(test, taken),
  }
}

// Immediate tests may also use the last value read from an upvalue.
// Across a callback only unchanged, uncaptured locals are stable.
#[derive(Clone, Copy)]
pub(super) struct Guard<'a> {
  test: &'a Expr,
  taken: bool,
  constants: &'a [Constant],
  pub stable: Registers,
  immediate: bool,
}

impl<'a> Guard<'a> {
  pub fn new(test: &'a Expr, taken: bool, constants: &'a [Constant]) -> Self {
    Self {
      test,
      taken,
      constants,
      stable: Registers::EMPTY,
      immediate: true,
    }
  }

  pub fn reads(self) -> Registers {
    self.test.reads()
  }

  pub fn after_effect(self) -> Option<Self> {
    (self.stable != Registers::EMPTY).then_some(Self {
      immediate: false,
      ..self
    })
  }

  fn known(self, term: &Expr, purpose: GuardUse) -> Option<bool> {
    let mut inputs = Inputs::new(self.constants);
    let (source, values) = inputs.outcomes(term)?;
    let stable = matches!(source, Reg(r) | RetainedLocal(r) if self.stable.contains(*r));
    if !self.immediate && !stable {
      return None;
    }
    let mut possible = [true; INPUTS.len()];
    let mut seen = false;
    visit_tests(self.test, self.taken, purpose, &mut |guard, outcome| {
      let mut guard_inputs = inputs;
      let Some((binding, results)) = guard_inputs.outcomes(guard) else {
        return stable || guard.inert();
      };
      if source.common_binding(binding).is_some() {
        inputs = guard_inputs;
        seen = true;
        for (active, result) in possible.iter_mut().zip(results) {
          *active &= result.truth() == outcome;
        }
      }
      true
    });
    if !seen {
      return None;
    }
    let mut remaining = possible
      .into_iter()
      .zip(values)
      .filter_map(|(active, v)| active.then_some(v.truth()));
    let first = remaining.next()?;
    remaining.all(|value| value == first).then_some(first)
  }

  pub fn apply(self, expr: &mut Expr, truth_only: bool, frame: Option<usize>) {
    self.refine(
      expr,
      Needed {
        frame,
        ..if truth_only { TEST } else { VALUE }
      },
    );
  }

  // A known skipped edge can still return its original nil or false.
  fn refine(self, expr: &mut Expr, needed: Needed) -> Option<bool> {
    while let Binary(op @ ("and" | "or"), left, right, _) = expr {
      let pass = *op == "and";
      if needed.reserves(right) {
        return None;
      }
      let Some(truth) = self.refine(left, needed.left_use(pass)) else {
        // A local test or comparison against a literal cannot
        // invalidate facts about an upvalue or captured local.
        if needed.frame.is_none() && left.callback_free() {
          self.refine(right, needed);
        } else if let Some(guard) = self.after_effect() {
          guard.refine(right, needed);
        }
        return None;
      };
      if truth != pass {
        *expr = std::mem::replace(left, Nil);
        return Some(truth);
      }
      *expr = std::mem::replace(right, Nil);
    }
    let v = self.known(expr, GuardUse::Rewrite)?;
    if !needed.observes(v) || expr.is_boolean() {
      *expr = Bool(v);
    }
    Some(v)
  }
}
