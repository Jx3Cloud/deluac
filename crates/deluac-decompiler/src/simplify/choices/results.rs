//! Forward scalar writes into a return without moving earlier effects.
use super::{returned_value, ReadableChoices};
use crate::ir::{Expr, Stmt};
use Expr::*;

fn scalar_write(stmt: &Stmt) -> Option<(usize, &Expr)> {
  let Stmt::Set(to, values) = stmt else {
    return None;
  };
  let ([Reg(slot)], [value]) = (to.as_slice(), values.as_slice()) else {
    return None;
  };
  (!to.declares_globals
    && to.attributes.is_empty()
    && !matches!(value, RetainedInitializer(_) | Spread(_) | PaddedNil))
  .then_some((*slot, value))
}

// Only the first operand runs unconditionally, before the rest of
// this expression. A second read anywhere else needs the stored value.
fn inline_first(result: &Expr, slot: usize, value: &Expr) -> Option<Expr> {
  match result {
    Reg(r) | RetainedLocal(r) if *r == slot => Some(value.clone()),
    Unary(op, arg) => Some(Unary(*op, Box::new(inline_first(arg, slot, value)?))),
    // A native register operand of a comparison or arithmetic operation
    // can be read after the other operand. Do not change that order.
    Binary(op, left, right, _)
      if (matches!(*op, "and" | "or") || right.inert()) && !right.reads().contains(slot) =>
    {
      Some(crate::ir::binary(
        op,
        inline_first(left, slot, value)?,
        right.as_ref().clone(),
      ))
    }
    _ => None,
  }
}

impl ReadableChoices<'_> {
  // In a list of results Lua also adjusts the first expression to one
  // value. A following spread can keep its original number of results.
  fn inline_write(&self, slot: usize, value: &Expr, ret: &mut Stmt) -> bool {
    let Stmt::Return { values, site } = ret else {
      return false;
    };
    let Some((first, rest)) = values.split_first_mut() else {
      return false;
    };
    if self.observable.contains(slot) || rest.iter().any(|e| e.reads().contains(slot)) {
      return false;
    }
    let Some(replacement) = inline_first(first, slot, value).filter(|e| self.allows_return(e))
    else {
      return false;
    };
    *first = replacement;
    *site = None;
    true
  }

  // Every path must either leave the function or supply exactly one
  // value for this return. Check every arm before changing any of them.
  pub(super) fn forward_result(&self, body: &mut Vec<Stmt>, following: &mut Option<Stmt>) {
    let Some((last, prefix)) = body.split_last_mut() else {
      return;
    };
    if let Some((slot, value)) = scalar_write(last) {
      if following
        .as_mut()
        .is_some_and(|ret| self.inline_write(slot, value, ret))
      {
        body.pop();
      }
      return;
    }
    let Some(result) = returned_value(following.as_slice()) else {
      return;
    };
    let (Reg(slot) | RetainedLocal(slot)) = result else {
      return;
    };
    if self.reserved.contains(*slot) {
      return;
    }
    // A missing arm keeps the prior value. A literal or an uncaptured
    // local is unchanged even if the tests call arbitrary Lua code.
    let (prefix, default) = match prefix.split_last() {
      Some((Stmt::Set(to, values), earlier))
        if matches!(to.as_slice(), [Reg(dst)] if dst == slot)
          && !to.declares_globals
          && to.attributes.is_empty()
          && match values.as_slice() {
            [Nil | Bool(_) | K(_)] => true,
            [Reg(r) | RetainedLocal(r)] => r != slot && !self.observable.contains(*r),
            _ => false,
          } =>
      {
        (earlier, Some(values[0].clone()))
      }
      _ => (&*prefix, None),
    };
    let explicit = default.is_some();
    let default = default.or_else(|| self.implicit_nil.contains(*slot).then_some(Nil));
    if prefix.iter().any(|s| s.free_registers().contains(*slot)) {
      return;
    }
    let writes = |statement: &Stmt| {
      scalar_write(statement).is_some_and(|(dst, value)| {
        dst == *slot && !value.reads().contains(*slot) && self.allows_return(value)
      })
    };
    let supplies = |arm: &[Stmt]| match arm {
      [stmt @ Stmt::Return { .. }] => !stmt.free_registers().contains(*slot),
      [only] => writes(only),
      _ => false,
    };
    let fallback = |tail: &[Stmt]| supplies(tail) || tail.is_empty() && default.is_some();
    let tail = match last {
      Stmt::If(test, yes, no) if !test.reads().contains(*slot) && supplies(yes) && fallback(no) => {
        forward(&mut yes[0]);
        no
      }
      Stmt::ElseIf(arms, no)
        if fallback(no)
          && arms
            .iter()
            .all(|(test, arm)| !test.reads().contains(*slot) && supplies(arm)) =>
      {
        for (_, arm) in arms {
          forward(&mut arm[0]);
        }
        no
      }
      _ => return,
    };
    if let Some(last) = tail.first_mut() {
      forward(last);
      *following = None;
    } else {
      *following = default.map(|e| Stmt::synthetic_return(vec![e]));
    }
    if explicit {
      body.remove(body.len() - 2);
    }
  }
}

// A call or vararg without Spread stays scalar. The return renderer
// parenthesizes it at the end of the value list.
fn forward(stmt: &mut Stmt) {
  if let Stmt::Set(_, values) = stmt {
    *stmt = Stmt::synthetic_return(std::mem::take(values));
  }
}
