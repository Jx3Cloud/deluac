use super::{global_name, Constant, Expr, NormalizedPrototype, Stmt, UnaryOp};
use crate::registers::{range, slot, Registers};

#[derive(Debug, Default)]
pub(crate) struct ParameterNames<'a> {
  pub fields: Vec<Option<&'a str>>,
  // Method receivers must still name the incoming object.
  pub unchanged: Registers,
  // Supplying a default can preserve the role of an input even
  // though it can change the value held by its slot.
  pub roles: Registers,
}

// Recognize only a leading series of simple defaults. No other
// parameters may be written by the guards or their alternatives.
fn default_slot(f: &NormalizedPrototype<'_>, stmt: &Stmt) -> Option<usize> {
  use Expr::*;
  let Stmt::If(condition, yes, no) = stmt else {
    return None;
  };
  if !no.is_empty() {
    return None;
  }
  let nil = |e: &Expr| {
    matches!(e, Nil) || matches!(e, K(k) if matches!(f.constants.get(*k), Some(Constant::Nil)))
  };
  let input = match &condition.expr {
    Unary(UnaryOp::Not, value) => value.as_ref(),
    Binary("==", a, b, _) if nil(a) => b.as_ref(),
    Binary("==", a, b, _) if nil(b) => a.as_ref(),
    _ => return None,
  };
  let (Reg(r) | RetainedLocal(r)) = *input else {
    return None;
  };
  let n = usize::from(f.signature.parameters);
  let (last, setup) = yes.split_last()?;
  let Stmt::Set(to, value) = last else {
    return None;
  };
  if r >= n || !matches!(to.as_slice(), [Reg(dst) | RetainedLocal(dst)] if *dst == r) {
    return None;
  }
  match (setup, value.as_slice()) {
    ([], [K(_) | Bool(_) | Nil | Global(_)]) => Some(r),
    // NEWTABLE can place an empty table above the parameters first.
    ([Stmt::Set(dst, table)], [Reg(src)])
      if *src >= n
        && dst.as_slice() == [Reg(*src)]
        && matches!(table.as_slice(), [Table { fields, .. }] if fields.is_empty()) =>
    {
      Some(r)
    }
    _ => None,
  }
}

pub(super) fn parameter_names<'a>(
  f: &'a NormalizedPrototype<'a>,
  body: &[Stmt],
  unstable: Registers,
  infer_roles: bool,
) -> ParameterNames<'a> {
  let count = usize::from(f.signature.parameters);
  if (Registers::below(count) & !unstable) == Registers::EMPTY {
    return ParameterNames::default();
  }
  let mut names = vec![None; count];
  let mut rejected = unstable;
  let mut defaults = Registers::EMPTY;
  let mut rest = body;
  if infer_roles {
    while let Some((first, tail)) = rest.split_first() {
      let Some(r) = default_slot(f, first) else {
        break;
      };
      defaults |= slot(r);
      rest = tail;
    }
  }
  Stmt::visit(rest, |stmt| match stmt {
    Stmt::Set(dst, src) => {
      for (i, target) in dst.iter().enumerate() {
        match target {
          Expr::Reg(r) | Expr::RetainedLocal(r) => rejected |= slot(*r),
          Expr::Field(_, key) => {
            let (Expr::K(k), Some(Expr::Reg(r) | Expr::RetainedLocal(r))) =
              (key.as_ref(), src.get(i))
            else {
              continue;
            };
            let (Some(name), Some(hint)) = (names.get_mut(*r), global_name(f, *k)) else {
              continue;
            };
            if name.is_some_and(|old| old != hint) {
              rejected |= slot(*r);
            } else {
              *name = Some(hint);
            }
          }
          _ => {}
        }
      }
    }
    Stmt::For(r, ..) => rejected |= slot(*r),
    Stmt::Each(r, count, ..) => rejected |= range(*r, *r + count),
    Stmt::Locals(slots, ..) | Stmt::Close { slots, .. } => rejected |= *slots,
    _ => {}
  });
  for (r, name) in names.iter_mut().enumerate() {
    if rejected.contains(r) {
      *name = None;
    }
  }
  let roles = Registers::below(count) & !rejected;
  ParameterNames {
    fields: names,
    unchanged: roles & !defaults,
    roles,
  }
}
