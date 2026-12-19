//! Share a call or store when its branches select just one scalar operand.
use super::{readable_choice, retained_value, ChoiceSite, ReadableChoices};
use crate::ir::{binary, Condition, Expr, Stmt, UnaryOp};
use crate::simplify::readability::{compact_result, complexity};
use crate::source::OptimizationLevel;
use Expr::*;

fn difference(a: &[Expr], b: &[Expr]) -> Option<usize> {
  if a.len() != b.len() || a.len() > 4 {
    return None;
  }
  let index = a.iter().zip(b).position(|(x, y)| x != y)?;
  (a[index + 1..] == b[index + 1..]).then_some(index)
}

impl ReadableChoices<'_> {
  // Moving the test into an argument puts the callee and earlier arguments
  // before it. Either the test or every operand it crosses must be stable
  // even in the presence of callbacks (including __index and __eq).
  fn stable(&self, e: &Expr) -> bool {
    match e {
      Reg(r) | RetainedLocal(r) => !self.observable.contains(*r),
      K(_) | Bool(_) | Nil => true,
      Unary(UnaryOp::Not, v) => self.stable(v),
      Binary("==" | "~=", a, b, _) if matches!(**a, K(_) | Bool(_) | Nil) => self.stable(b),
      Binary("==" | "~=", a, b, _) if matches!(**b, K(_) | Bool(_) | Nil) => self.stable(a),
      _ => false,
    }
  }

  // Moving a test past the callee, earlier arguments or earlier results
  // can overwrite a reference before a lookup in the test. Conversely,
  // the shifted test may leave a new reference for a later callback.
  fn can_delay(&self, test: &Condition, slot: usize, prefix: &[Expr]) -> bool {
    self.choice_frame.is_none()
      && test
        .term_instructions(0, 1)
        .and_then(|span| self.reference_frames.get(span.start))
        .is_some_and(|frame| usize::from(frame.top) <= slot)
      && prefix.iter().all(|v| self.stable(v))
  }

  fn selected_operand(&self, test: &Expr, a: &Expr, b: &Expr) -> Option<Expr> {
    if !a.inert() || !b.inert() {
      return None;
    }
    let constants = &self.function.constants;
    let value = retained_value(test, a, b, OptimizationLevel::Readable)
      .or_else(|| readable_choice(test, a, b, constants, ChoiceSite::Return))?;
    compact_result(&value, constants).then_some(value)
  }

  fn shared_call(&self, test: &Condition, a: &Expr, b: &Expr) -> Option<Expr> {
    let (left, right, fixed) = match (a, b) {
      (Call(f, x, i), Call(g, y, j)) if f == g && i == j => (x, y, self.stable(f)),
      (Method(f, name, x, i), Method(g, other, y, j)) if f == g && name == other && i == j => {
        (x, y, false)
      }
      _ => return None,
    };
    let i = difference(left, right)?;
    if !self.stable(test) && !(fixed && self.can_delay(test, a.frame_base()?, &left[..i])) {
      return None;
    }
    let value = self.selected_operand(test, &left[i], &right[i])?;
    if self
      .readability
      .args_inline_max_complexity
      .is_some_and(|max| complexity(&value) > max)
    {
      return None;
    }
    let mut call = a.clone();
    let (Call(_, args, _) | Method(_, _, args, _)) = &mut call else {
      unreachable!()
    };
    args[i] = value;
    (compact_result(&call, &self.function.constants) && crate::render::fits_expression(&call))
      .then_some(call)
  }

  // Captures and upvalues are still live after scope recovery. A skipped
  // write to the tested binding can store its own value without invoking
  // user code. A global or table field could have __index or __newindex.
  fn guarded_write(&self, test: &Expr, assignment: &Stmt) -> Option<Stmt> {
    let Stmt::Set(to, values) = assignment else {
      return None;
    };
    let ([binding @ (Reg(_) | Up(_))], [value]) = (to.as_slice(), values.as_slice()) else {
      return None;
    };
    if to.declares_globals
      || !to.attributes.is_empty()
      || to.declaration.is_some()
      || matches!(value, Nil | PaddedNil | RetainedInitializer(_) | Spread(_))
    {
      return None;
    }
    if value.common_binding(binding).is_some() {
      return None;
    }
    let (op, tested) = match test {
      Unary(UnaryOp::Not, x) => ("or", x.as_ref()),
      _ => ("and", test),
    };
    let result = binary(op, tested.common_binding(binding)?, value.clone());
    if !matches!(value, Table { fields, .. } if fields.is_empty())
      && !compact_result(&result, &self.function.constants)
    {
      return None;
    }
    Some(Stmt::Set(to.clone(), vec![result]))
  }

  pub(super) fn shared_action(&self, stmt: &Stmt) -> Option<Stmt> {
    let Stmt::If(test, yes, no) = stmt else {
      return None;
    };
    if test.explicit_skip().is_some() || super::unused::keeps_skipped_arm(test) {
      return None;
    }
    match (yes.as_slice(), no.as_slice()) {
      ([assignment], []) => self.guarded_write(test, assignment),
      (
        [Stmt::Call {
          base,
          expression: a,
        }],
        [Stmt::Call { expression: b, .. }],
      ) => Some(Stmt::Call {
        base: *base,
        expression: self.shared_call(test, a, b)?,
      }),
      ([Stmt::Set(to, x)], [Stmt::Set(other, y)])
        if to == other && !to.declares_globals && to.attributes.is_empty() =>
      {
        let ([target], [a], [b]) = (to.as_slice(), x.as_slice(), y.as_slice()) else {
          return None;
        };
        // Both stores may use an immediate operand. Selecting the
        // value first introduces a slot visible to __newindex.
        if matches!(target, Field(..) | Global(_))
          && (test.observed_result()
            || to
              .range()
              .and_then(|span| self.reference_frames.get(span.start))
              .is_some_and(|frame| {
                frame.observed
                  || self.choice_frame.is_some()
                    && usize::from(frame.top) > self.function.incoming_registers()
              }))
        {
          return None;
        }
        let fixed = match target {
          Up(_) => true,
          Field(table, key) => self.stable(table) && self.stable(key),
          Global(_) => false,
          _ => return None,
        };
        if !fixed && !self.stable(test) {
          return None;
        }
        let value = self.selected_operand(test, a, b)?;
        Some(Stmt::assign(vec![target.clone()], vec![value]))
      }
      _ => None,
    }
  }

  pub(super) fn shared_return(&self, stmt: &mut Stmt, following: &[Stmt]) -> Option<Stmt> {
    let Stmt::If(test, yes, no) = stmt else {
      return None;
    };
    if test.explicit_skip().is_some() || super::unused::keeps_skipped_arm(test) {
      return None;
    }
    let no = if no.is_empty() {
      following
    } else {
      no.as_slice()
    };
    let (
      [Stmt::Return { values: a, site }],
      [Stmt::Return {
        values: b,
        site: other,
      }],
    ) = (yes.as_mut_slice(), no)
    else {
      return None;
    };
    let i = difference(a, b)?;
    // Both paths start writing results at the same slot. Keep it as a
    // boundary for locals that end before a return operand runs.
    if site != other {
      return None;
    }
    if i > 0 && !self.stable(test) && !self.can_delay(test, site.as_ref()?.base, &a[..i]) {
      return None;
    }
    // Keep the surrounding call's result mode. In particular a tail
    // call can still return zero, one or several values on either path.
    let value = match (&a[i], &b[i]) {
      (Spread(left), Spread(right)) => Spread(Box::new(self.shared_call(test, left, right)?)),
      (left @ (Call(..) | Method(..)), right) => self.shared_call(test, left, right)?,
      (x, y) if a.len() > 1 => self.selected_operand(test, x, y)?,
      _ => return None,
    };
    if !self.allows_return(&value) {
      return None;
    }
    let mut values = a.clone();
    values[i] = value;
    Some(Stmt::Return {
      site: site.take(),
      values,
    })
  }
}
