//! Normalize expressions while preserving side effects and Lua value semantics.
use crate::func::Constant;
use crate::ir::{boolean, invert_guard, Expr, UnaryOp};
use crate::registers::{slot as bit, Registers as Live};
use crate::source::OptimizationLevel;
use Expr::*;

impl Expr {
  fn can_invert_without_not(&self) -> bool {
    match self {
      Unary(UnaryOp::Not, _) | Binary("==" | "~=", _, _, _) => true,
      Binary("and" | "or", a, b, _) => a.can_invert_without_not() && b.can_invert_without_not(),
      _ => false,
    }
  }
  pub(super) fn inert(&self) -> bool {
    matches!(
      self,
      Reg(_) | RetainedLocal(_) | K(_) | Bool(_) | Nil | Up(_) | TableUpvalue(_) | LegacyArgs
    )
  }
  fn truth(&self, constants: &[Constant]) -> Option<bool> {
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

pub(crate) fn simplify_expr(
  e: &mut Expr,
  pins: Live,
  constants: &[Constant],
  optimization: OptimizationLevel,
) -> bool {
  let mut changed = false;
  match e {
    Field(a, b) | Binary(_, a, b, _) => {
      changed |= simplify_expr(a, pins, constants, optimization);
      changed |= simplify_expr(b, pins, constants, optimization)
    }
    Unary(_, a) | Spread(a) | SingleResult(a) => {
      changed |= simplify_expr(a, pins, constants, optimization)
    }
    Call(f, args, _) | Method(f, _, args, _) => {
      changed |= simplify_expr(f, pins, constants, optimization);
      for v in args.iter_mut() {
        changed |= simplify_expr(v, pins, constants, optimization)
      }
    }
    Table {
      fields: entries, ..
    } => {
      for (k, v) in entries {
        if let Some(k) = k {
          changed |= simplify_expr(k, pins, constants, optimization)
        }
        changed |= simplify_expr(v, pins, constants, optimization)
      }
    }
    _ => {}
  }
  if let Binary(op @ ("and" | "or"), left, right, _) = e {
    if optimization == OptimizationLevel::Readable {
      // The test and the selected value can carry different binding
      // requirements even when both read the same local.
      if let (Reg(a), RetainedLocal(b)) | (RetainedLocal(a), Reg(b)) = (&**left, &**right) {
        if a == b {
          *e = RetainedLocal(*a);
          return true;
        }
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
  // Negating a short circuit can yield a literal test followed by
  // a materialized NOT. Preserve which operand the compiler tests
  // before it evaluates the right hand side.
  if optimization == OptimizationLevel::Roundtrip {
    if let Binary(op @ ("and" | "or"), left, right, None) = e {
      if let (Unary(UnaryOp::Not, first), Unary(UnaryOp::MaterializedNot, last)) =
        (&mut **left, &mut **right)
      {
        if matches!(**first, K(_) | Bool(_) | Nil) {
          let original = crate::ir::binary(
            if *op == "or" { "and" } else { "or" },
            std::mem::replace(&mut **first, Nil),
            std::mem::replace(&mut **last, Nil),
          );
          *e = Unary(UnaryOp::Not, Box::new(original));
          return true;
        }
      }
    }
  }
  if let Unary(UnaryOp::Not, inner) = e {
    if matches!(**inner, Binary("and" | "or", _, _, _)) && inner.can_invert_without_not() {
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
  // SELF caches the receiver before lookup. Colon syntax preserves that
  // evaluation order for an uncaptured local.
  if let Call(f, args, call_base) = e {
    if let Field(base, k) = &**f {
      if let (Reg(r), K(i), Some(Reg(arg))) = (&**base, &**k, args.first()) {
        if r == arg && pins & bit(*r) == Live::EMPTY {
          if let Some(bytes) = constants.get(*i).and_then(Constant::as_string) {
            if let Some(name) = crate::dialect::portable_identifier(bytes) {
              *e = Method(
                base.clone(),
                name.into(),
                args.drain(1..).collect(),
                *call_base,
              );
              return true;
            }
          }
        }
      }
    }
  }
  changed
}
