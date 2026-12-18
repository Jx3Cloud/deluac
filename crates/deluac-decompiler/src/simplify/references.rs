//! A temporary may be overwritten as soon as its value is consumed. A
//! local can keep the value alive through later callbacks in the same
//! expression, including metamethods. Weak tables expose the difference.
use super::allocation::{
  choice_tests_register, direct_guard_frame, first_test, guard_call_at, operand_frame_base,
};
use crate::ir::{Expr, Stmt, UnaryOp};
use crate::source::OptimizationLevel;
use Expr::*;

// Moving a lookup into `return report(1, key)` writes the function
// and the first argument before evaluating the lookup. A metamethod
// can observe an object that those writes would otherwise release.
pub(super) fn keeps_evaluation(
  stmt: &Stmt,
  slot: usize,
  consumer: &Stmt,
  reference_tops: &[u8],
) -> bool {
  let Stmt::Set(to, values) = stmt else {
    return false;
  };
  !values.iter().all(Expr::inert)
    && to
      .range()
      .and_then(|span| reference_tops.get(span.start))
      .is_some_and(|&height| usize::from(height) > slot)
    && changes_order(consumer, slot)
}

fn changes_order(stmt: &Stmt, slot: usize) -> bool {
  // A constructor writes its table first. A call writes its callee
  // first, so forwarding directly into the callee remains possible.
  fn stages(expr: &Expr, slot: usize) -> bool {
    let next = |e: &Expr| stages(e, slot);
    match expr {
      Call(f, args, base) | Method(f, _, args, base) => {
        *base == slot + 1 && args.iter().any(|v| v.reads().contains(slot))
          || next(f)
          || args.iter().any(next)
      }
      Table { base, .. } => *base == slot + 1 && expr.reads().contains(slot),
      Field(a, b) | Binary(_, a, b, _) => next(a) || next(b),
      Spread(x) | Unary(_, x) | SingleResult(x) => next(x),
      _ => false,
    }
  }
  let (values, returning) = match stmt {
    Stmt::Return { site, values } => (values, site.as_ref().is_some_and(|s| s.base == slot + 1)),
    Stmt::Set(to, values) => {
      if matches!(to.as_slice(), [Field(..)])
        && to.temporary_base(values) == Some(slot + 1)
        && values
          .iter()
          .any(|v| matches!(v, Binary("and" | "or", ..)) && choice_tests_register(v, slot))
      {
        return true;
      }
      (values, false)
    }
    _ => return false,
  };
  values.iter().enumerate().any(|(i, v)| {
    returning && (i > 0 || matches!(v, Field(..))) && v.reads().contains(slot) || stages(v, slot)
  })
}

pub(super) fn needs_reference(value: &Expr) -> bool {
  !matches!(value, Nil | Bool(_) | K(_)) && !value.is_boolean()
}

fn local(expr: &Expr, slot: usize) -> bool {
  matches!(expr, Reg(r) | RetainedLocal(r) if *r == slot)
}

// The caller checks that the operand is evaluated once and unconditionally.
// A direct operand remains on the stack through the operation. A derived
// value, such as item.id, may already have displaced item in that slot.
pub(super) fn retains_value(expr: &Expr, slot: usize, later: bool, tail: bool) -> bool {
  if local(expr, slot) {
    return true;
  }
  if let Binary("or", lhs, _, _) = expr {
    // Only nil and false can take the fallback. A collectible value
    // passes straight through a default expression.
    if local(lhs, slot) {
      return true;
    }
  }
  if later {
    return false;
  }
  let nested = |v: &Expr, later| retains_value(v, slot, later, false);
  let operand = |v: &Expr| !v.reads().contains(slot) || local(v, slot);
  match expr {
    Spread(v) => retains_value(v, slot, false, tail),
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, v) | SingleResult(v) => nested(v, false),
    Binary("and" | "or", lhs, rhs, _) => rhs.inert() && nested(lhs, false),
    // Equality against a scalar literal cannot invoke __eq.
    Binary("==" | "~=", lhs, rhs, _) if matches!(**rhs, K(_) | Nil | Bool(_)) => nested(lhs, false),
    Binary("==" | "~=", lhs, rhs, _) if matches!(**lhs, K(_) | Nil | Bool(_)) => nested(rhs, false),
    Unary(_, v) => local(v, slot),
    Field(a, b) | Binary(_, a, b, _) => operand(a) && operand(b),
    Call(f, args, _) | Method(f, _, args, _) if tail => {
      // Only a real tail call releases the caller's frame. During
      // argument evaluation and method lookup the caller is still live.
      // Even a final f() or return (f()) may need the caller's copy.
      // A callable table can clear self and collect inside __call.
      let mut later = false;
      for arg in args.iter().rev() {
        if arg.reads().contains(slot) {
          return nested(arg, later);
        }
        later |= !arg.inert();
      }
      nested(f, later || matches!(expr, Method(..)))
    }
    _ => false,
  }
}

// A callback in a short-circuit expression can see an earlier value via
// a weak table. Follow nested choices and negations to the call frame.
fn fallback_call_at(test: &Expr, base: usize) -> bool {
  match test {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) => fallback_call_at(inner, base),
    Binary("and" | "or", a, b, _) => {
      fallback_call_at(a, base) || guard_call_at(first_test(b), base) || fallback_call_at(b, base)
    }
    _ => false,
  }
}

// Once a call or table is folded, a guard on the earlier binding
// can be nested anywhere in its arguments, fields or keys.
fn tests_operand(e: &Expr, slot: usize) -> bool {
  let nested = |v: &Expr| tests_operand(v, slot);
  match e {
    Binary("and" | "or", lhs, rhs, _) => lhs.reads().contains(slot) || nested(rhs),
    Binary(_, a, b, _) | Field(a, b) => nested(a) || nested(b),
    Unary(_, v) | SingleResult(v) | Spread(v) => nested(v),
    Call(f, args, _) | Method(f, _, args, _) => nested(f) || args.iter().any(nested),
    Table { fields, .. } => fields
      .iter()
      .any(|(k, v)| k.as_ref().is_some_and(nested) || nested(v)),
    _ => false,
  }
}

// A register read below a call, constructor or return frame can keep
// a local alive even when this is its last read. Wait for the full
// return expression before deciding whether it can consume the value.
pub(super) fn keeps_operand(
  slot: usize,
  value: &Expr,
  next: &Stmt,
  following: Option<&Stmt>,
  mode: OptimizationLevel,
) -> bool {
  let readable = mode == OptimizationLevel::Readable;
  if readable && (value.inert() || value.is_boolean()) {
    return false;
  }
  let base = slot + 1;
  let nested = |expr: &Expr| expr.frame_base() == Some(base) && tests_operand(expr, slot);
  let adjacent = || {
    following.is_some_and(|stmt| {
    operand_frame_base(stmt) == Some(base)
      || matches!(stmt, Stmt::Return { site: Some(site), values } if !values.is_empty() && site.base == base)
  })
  };
  match next {
    Stmt::If(test, yes, no) if readable => {
      choice_tests_register(test, slot)
        && (fallback_call_at(test, base)
          || direct_guard_frame(test, yes, no) == Some(base)
          || yes.is_empty() && no.is_empty() && adjacent())
    }
    Stmt::Call {
      base: call,
      expression,
    } => readable && *call == base && expression.reads().contains(slot),
    Stmt::Return { site, values } => {
      let above = readable && site.as_ref().is_some_and(|s| s.base == base);
      values.iter().any(|expr| match expr {
        Table { .. } => nested(expr),
        // A selected key above the local is copied with TESTSET.
        // Folding its producer into the key can lose that copy.
        Field(_, key)
          if site.as_ref().is_some_and(|s| s.base == base)
            && matches!(**key, Binary("and" | "or", ..))
            && choice_tests_register(key, slot) =>
        {
          true
        }
        _ => above && expr.reads().contains(slot),
      })
    }
    Stmt::Set(targets, values) => values.iter().any(|expr| {
      if nested(expr) {
        return true;
      }
      if !choice_tests_register(expr, slot) {
        return false;
      }
      if fallback_call_at(expr, base) {
        return true;
      }
      // The choice produced a new local above the tested value or a
      // store consumed its result before the next temporary was allocated.
      readable
        && (expr.is_boolean() || matches!(expr, Binary("and" | "or", ..)))
        && (matches!(targets.as_slice(), [Reg(dst)] if *dst == base)
          || !targets
            .iter()
            .any(|dst| matches!(dst, Reg(s) if *s == slot))
            && adjacent())
    }),
    _ => false,
  }
}
