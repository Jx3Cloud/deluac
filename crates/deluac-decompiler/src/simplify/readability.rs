//! Keep a bytecode temporary when substituting it would exceed an explicit
//! expression budget. This only vetoes an existing fold. It cannot introduce
//! a new evaluation, move a side effect, or change the result count of a call.
use super::propagation::operands;
use crate::func::Constant;
use crate::ir::{Expr, Stmt};
use crate::source::ReadabilityOptions;
use Expr::*;

impl ReadabilityOptions {
  pub(super) fn allows_inline(&self, consumer: &mut Stmt, reg: usize, value: &Expr) -> bool {
    if *self == Self::default() {
      return true;
    }
    let cost = complexity(value);
    if cost == 0 {
      return true;
    }
    let fits = |e: &Expr, limit: Option<usize>| {
      limit.is_none_or(|max| !e.reads().contains(reg) || complexity(e) + cost <= max)
    };
    if let Stmt::Return { values, .. } = consumer {
      if !values
        .iter()
        .all(|v| fits(v, self.return_inline_max_complexity))
      {
        return false;
      }
    }
    let mut allowed = true;
    if let Stmt::Set(targets, _) = consumer {
      // The operand walker visits the receiver and key of a store separately.
      for target in targets.iter() {
        if let Field(base, key) = target {
          allowed &= fits(base, self.access_base_inline_max_complexity)
            && fits(key, self.index_inline_max_complexity);
        }
      }
    }
    operands(consumer, |operand| {
      allowed &= self.fits_nested(operand, &fits);
    });
    allowed
  }

  fn fits_nested(&self, e: &Expr, fits: &impl Fn(&Expr, Option<usize>) -> bool) -> bool {
    let nested = |v: &Expr| self.fits_nested(v, fits);
    match e {
      Field(base, key) => {
        fits(base, self.access_base_inline_max_complexity)
          && fits(key, self.index_inline_max_complexity)
          && nested(base)
          && nested(key)
      }
      Call(f, args, _) | Method(f, _, args, _) => {
        (!matches!(e, Method(..)) || fits(f, self.access_base_inline_max_complexity))
          && nested(f)
          && args
            .iter()
            .all(|v| fits(v, self.args_inline_max_complexity) && nested(v))
      }
      Table { fields, .. } => fields.iter().all(|(k, v)| {
        k.as_ref()
          .is_none_or(|k| fits(k, self.index_inline_max_complexity) && nested(k))
          && nested(v)
      }),
      Binary(_, l, r, _) => nested(l) && nested(r),
      Unary(_, v) | Spread(v) | SingleResult(v) | RetainedInitializer(v) => nested(v),
      _ => true,
    }
  }
}

// Count operators, lookups, calls and constructed fields. Plain names and
// constants cost nothing. Grouping and arity markers do not add operations.
pub(super) fn complexity(e: &Expr) -> usize {
  measure(e, &mut |_| {})
}

// A named temporary can be easier to follow than several chained
// calls or a format string inserted into a larger return expression.
pub(super) fn compact_result(e: &Expr, constants: &[Constant]) -> bool {
  let mut calls = 0;
  let mut bytes = 0usize;
  let mut block = false;
  let operations = measure(e, &mut |value| match value {
    Call(..) => calls += 1,
    Method(_, name, ..) => {
      calls += 1;
      bytes = bytes.saturating_add(name.len());
    }
    K(k) => {
      if let Some(text) = constants.get(*k).and_then(Constant::as_string) {
        bytes = bytes.saturating_add(text.len().saturating_sub(1));
      }
    }
    Table { .. } | Closure { .. } => block = true,
    _ => {}
  });
  // Leave room for the return list and indentation at the default width.
  !block && operations <= 4 && calls <= 2 && bytes <= 48
}

fn measure(e: &Expr, visit: &mut impl FnMut(&Expr)) -> usize {
  visit(e);
  let mut cost = |value: &Expr| measure(value, visit);
  match e {
    Field(l, r) | Binary(_, l, r, _) => 1 + cost(l) + cost(r),
    Unary(_, v) => 1 + cost(v),
    Spread(v) | SingleResult(v) | RetainedInitializer(v) => cost(v),
    Call(f, args, _) | Method(f, _, args, _) => 1 + cost(f) + args.iter().map(cost).sum::<usize>(),
    Table { fields, .. } => {
      1 + fields
        .iter()
        .map(|(k, v)| 1 + k.as_ref().map_or(0, &mut cost) + cost(v))
        .sum::<usize>()
    }
    Closure { .. } => 1,
    _ => 0,
  }
}
