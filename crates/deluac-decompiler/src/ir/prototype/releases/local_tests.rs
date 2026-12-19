//! Direct tests of locals with known values or a known truth value.
use super::values::{Known, Value};
use crate::bytecode::Operation;
use crate::func::Constant;
use crate::ir::{Condition, Expr, Lift, Stmt, UnaryOp};
use crate::registers::Registers;

// A logical operator selects an operand and produces exactly one value.
// Preserve that operand and Lua's single-result adjustment when a
// call or vararg becomes the entire return expression.
pub(super) fn simplify_value(
  lift: &Lift<'_>,
  protected: Registers,
  known: &Known,
  statement: &mut Stmt,
  following: Option<&Stmt>,
) -> Option<()> {
  let (value, pc, returned, destination) = match statement {
    Stmt::Set(to, values) if to.attributes.is_empty() && !to.declares_globals => {
      let ([Expr::Reg(r) | Expr::RetainedLocal(r)], [v]) = (to.as_slice(), values.as_mut_slice())
      else {
        return None;
      };
      (v, to.range()?.start, false, Some(*r))
    }
    Stmt::Return {
      values,
      site: Some(site),
    } => {
      let single = values.len() == 1;
      (values.first_mut()?, site.instructions.start, single, None)
    }
    _ => return None,
  };
  if !matches!(value, Expr::Binary("and" | "or", ..))
    || lift
      .retained_tests
      .as_ref()
      .is_some_and(|t| t.frame.is_some_and(|frame| frame.observes_temporary))
  {
    return None;
  }
  let mut first = &mut *value;
  while matches!(first, Expr::Binary("and" | "or", head, _, None)
    if matches!(**head, Expr::Binary("and" | "or", ..)))
  {
    let Expr::Binary(_, head, _, _) = first else {
      unreachable!()
    };
    first = head;
  }
  let Expr::Binary(op @ ("and" | "or"), left, right, None) = first else {
    return None;
  };
  let (Expr::Reg(r) | Expr::RetainedLocal(r)) = **left else {
    return None;
  };
  let step = lift.graph.at(pc)?;
  // Keep an in-place update together with its initializer. A later
  // pass can combine both into one declaration. A test followed
  // by another write to the same slot also ties the two uses
  // together. Removing it can end the scope of higher locals.
  if destination == Some(r)
    || destination.is_some_and(|dst| dst < r)
      && r >= lift.f.argument_slots()
      && following
        .and_then(Stmt::local_initializer)
        .is_some_and(|slots| slots.contains(r))
    || protected.contains(r)
    || !matches!(step.operation, Operation::Test(_) | Operation::TestSet(_))
    || !step.flow.reads.contains(r)
  {
    return None;
  }
  let mut entry = known.clone();
  entry.advance(lift, pc);
  let truth = entry.truth(entry.value(r), &lift.f.constants)?;
  let chosen = if truth == (*op == "and") { right } else { left };
  if matches!(**chosen, Expr::Spread(_))
    || matches!(**chosen, Expr::Reg(r) | Expr::RetainedLocal(r) if destination == Some(r))
  {
    return None;
  }
  *first = std::mem::replace(chosen, Expr::Nil);
  if returned && matches!(value, Expr::Call(..) | Expr::Method(..) | Expr::Varargs) {
    *value = Expr::SingleResult(Box::new(std::mem::replace(value, Expr::Nil)));
  }
  Some(())
}

// Only one path reaches the right operand. On the edge where a
// short circuit leaves several possibilities, forget the extra facts.
fn terms(
  lift: &Lift<'_>,
  protected: Registers,
  input: &Known,
  expr: &mut Expr,
  sites: &mut impl Iterator<Item = usize>,
  fold: bool,
) -> Option<(Known, Known)> {
  if let Expr::Binary(op @ ("and" | "or"), a, b, None) = expr {
    let (yes, no) = terms(lift, protected, input, a, sites, fold)?;
    if *op == "and" {
      let (both, _) = terms(lift, protected, &yes, b, sites, fold)?;
      return Some((both, input.clone()));
    }
    let (_, neither) = terms(lift, protected, &no, b, sites, fold)?;
    return Some((input.clone(), neither));
  }
  let pc = sites.next()?;
  let check = LocalTest::read(lift, expr, protected, pc)?;
  let mut yes = input.clone();
  yes.advance(lift, pc);
  if fold {
    if let Some(result) = check.outcome(lift, &yes) {
      *expr = Expr::Bool(result);
    }
  }
  let mut no = yes.clone();
  check.assume(lift, &mut yes, true);
  check.assume(lift, &mut no, false);
  Some((yes, no))
}

// The right operand may be a call or lookup. Only remove the
// direct test when it always passes control to that operand.
pub(super) fn skip_prefix(
  lift: &Lift<'_>,
  protected: Registers,
  input: &Known,
  test: &mut Condition,
) -> Option<()> {
  if test.retains_write() || test.observed_result() || test.jump_literal() {
    return None;
  }
  let Expr::Binary(op @ ("and" | "or"), left, _, None) = &test.expr else {
    return None;
  };
  let pc = test.test_positions().next()?;
  let check = LocalTest::read(lift, left, protected, pc)?;
  let mut entry = input.clone();
  entry.advance(lift, pc);
  if check.outcome(lift, &entry)? != (*op == "and") {
    return None;
  }
  test.drop_first_test(lift)
}

pub(super) fn refine(
  lift: &Lift<'_>,
  protected: Registers,
  input: &Known,
  test: &mut Condition,
) -> Option<(Known, Known)> {
  let first = test.test_positions().next()?;
  let fold = lift
    .retained_tests
    .as_ref()
    .is_none_or(|t| t.frame.is_none_or(|frame| !frame.observes_temporary));
  if test.last_test() == Some(first) {
    if matches!(test.expr, Expr::Binary("and" | "or", ..)) {
      return None;
    }
    return terms(
      lift,
      protected,
      input,
      &mut test.expr,
      &mut std::iter::once(first),
      fold,
    );
  }
  // Inline terms only when each one corresponds to a direct test
  // in the original order. Avoid cloning large dispatchers.
  if !fold || test.test_positions().count() > 8 {
    return None;
  }
  let mut expr = test.expr.clone();
  let paths = {
    let mut sites = test.test_positions();
    let paths = terms(lift, protected, input, &mut expr, &mut sites, true)?;
    if sites.next().is_some() {
      return None;
    }
    paths
  };
  test.expr = expr;
  Some(paths)
}

// A true edge does not imply a boolean value. Keep the distinction
// between testing a local and comparing it with a particular literal.
struct LocalTest {
  register: usize,
  equal_to: Option<Value>,
  inverted: bool,
}

impl LocalTest {
  fn read(lift: &Lift<'_>, test: &Expr, protected: Registers, pc: usize) -> Option<Self> {
    let (register, equal_to, inverted) = match test {
      Expr::Reg(r) | Expr::RetainedLocal(r) => (*r, None, false),
      Expr::Unary(UnaryOp::Not, inner) => match **inner {
        Expr::Reg(r) | Expr::RetainedLocal(r) => (r, None, true),
        _ => return None,
      },
      Expr::Binary(op @ ("==" | "~="), a, b, None) => {
        let (reg, literal) = match (&**a, &**b) {
          (Expr::Reg(r) | Expr::RetainedLocal(r), value)
          | (value, Expr::Reg(r) | Expr::RetainedLocal(r)) => (*r, value),
          _ => return None,
        };
        let value = Value::literal(literal, &lift.f.constants)?;
        (reg, Some(value), *op == "~=")
      }
      _ => return None,
    };
    let step = lift.graph.at(pc)?;
    if protected.contains(register)
      || !matches!(step.operation, Operation::Test(_))
      || !step.flow.reads.contains(register)
    {
      return None;
    }
    Some(Self {
      register,
      equal_to,
      inverted,
    })
  }

  fn assume(&self, lift: &Lift<'_>, entry: &mut Known, taken: bool) {
    let matches = taken != self.inverted;
    match self.equal_to {
      None => entry.assume_truth(self.register, matches),
      Some(_) if !matches => {}
      // A number equal to the literal can have a different subtype
      // or a different sign bit. Both representations are truthy.
      Some(Value::Constant(k)) if lift.f.constants[k].as_string().is_none() => {
        entry.assume_truth(self.register, true);
      }
      Some(value) => entry.assume(self.register, value),
    }
  }

  fn outcome(&self, lift: &Lift<'_>, entry: &Known) -> Option<bool> {
    let value = entry.value(self.register);
    let matches = match self.equal_to {
      None => entry.truth(value, &lift.f.constants)?,
      Some(expected) => match (value, expected) {
        (Value::Copy(_), _) => {
          if entry.truth(value, &lift.f.constants)? == entry.truth(expected, &lift.f.constants)? {
            return None;
          }
          false
        }
        (Value::Constant(a), Value::Constant(b)) => {
          use Constant::*;
          match (&lift.f.constants[a], &lift.f.constants[b]) {
            (Number(x), Number(y)) if lift.f.number == 4 => {
              f32::from_bits(*x as u32) == f32::from_bits(*y as u32)
            }
            (Number(x), Number(y)) => f64::from_bits(*x) == f64::from_bits(*y),
            (Integer(_), Number(_)) | (Number(_), Integer(_)) => return None,
            (String(x) | LongString(x), other) => other.as_string() == Some(x.as_slice()),
            (left, right) => left == right,
          }
        }
        _ => value == expected,
      },
    };
    Some(matches != self.inverted)
  }
}
