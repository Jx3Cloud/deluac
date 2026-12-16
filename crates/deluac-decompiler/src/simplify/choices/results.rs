//! Forward a final scalar result through a fresh local.

use super::{returned_value, ReadableChoices};
use crate::ir::{Expr, Stmt};

impl ReadableChoices<'_> {
  // Every path must either leave the function or supply exactly one
  // value for this return. Check every arm before changing any of them.
  pub(super) fn forward_result(&self, body: &mut Vec<Stmt>, following: &mut Option<Stmt>) {
    let Some(Expr::Reg(slot) | Expr::RetainedLocal(slot)) = returned_value(following.as_slice())
    else {
      return;
    };
    let Some((last, prefix)) = body.split_last_mut() else {
      return;
    };
    if self.reserved.contains(*slot) {
      return;
    }
    // A missing arm keeps the prior value. Only a literal default
    // can move past the tests without changing effects or evaluation order.
    let (prefix, default) = match prefix.split_last() {
      Some((Stmt::Set(to, values), earlier))
        if matches!(to.as_slice(), [Expr::Reg(dst)] if dst == slot)
          && !to.declares_globals
          && to.attributes.is_empty()
          && matches!(values.as_slice(), [Expr::Nil | Expr::Bool(_) | Expr::K(_)]) =>
      {
        (earlier, Some(values[0].clone()))
      }
      _ => (&*prefix, None),
    };
    let explicit = default.is_some();
    let default = default.or_else(|| self.implicit_nil.contains(*slot).then_some(Expr::Nil));
    if prefix.iter().any(|s| s.free_registers().contains(*slot)) {
      return;
    }
    let writes = |statement: &Stmt| {
      let Stmt::Set(targets, values) = statement else {
        return false;
      };
      let ([Expr::Reg(dst)], [value]) = (targets.as_slice(), values.as_slice()) else {
        return false;
      };
      dst == slot
        && !targets.declares_globals
        && targets.attributes.is_empty()
        && !value.reads().contains(*slot)
        && !matches!(
          value,
          Expr::RetainedInitializer(_) | Expr::Spread(_) | Expr::PaddedNil
        )
        && self.allows_return(value)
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
      stmt if !explicit && writes(stmt) => {
        forward(stmt);
        *following = body.pop();
        return;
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
