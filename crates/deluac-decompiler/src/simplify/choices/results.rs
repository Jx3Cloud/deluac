//! Forward scalar writes to their only use without moving earlier effects.
use super::{returned_value, ReadableChoices};
use crate::ir::{Expr, Stmt};
use crate::simplify::references::{needs_reference, retains_value};
use crate::simplify::{propagation::substitute_single_read, readability::compact_result};
use crate::source::OptimizationLevel;
use Expr::*;

struct ScalarWrite<'a> {
  slot: usize,
  value: &'a Expr,
  end: Option<usize>,
}

fn scalar_write(stmt: &Stmt) -> Option<ScalarWrite<'_>> {
  let Stmt::Set(to, values) = stmt else {
    return None;
  };
  let ([Reg(slot)], [value]) = (to.as_slice(), values.as_slice()) else {
    return None;
  };
  (!to.declares_globals
    && to.attributes.is_empty()
    && !matches!(value, RetainedInitializer(_) | Spread(_) | PaddedNil))
  .then_some(ScalarWrite {
    slot: *slot,
    value,
    end: to.range().map(|pc| pc.end),
  })
}

// Simple operators read their first operand directly. A call, an
// indexing expression or a later result can hide more work in a single line.
fn direct_operand(result: &Expr, slot: usize) -> bool {
  match result {
    Reg(r) | RetainedLocal(r) => *r == slot,
    Unary(_, arg) => direct_operand(arg, slot),
    Binary(op, left, right, _) if matches!(*op, "and" | "or") || right.inert() => {
      direct_operand(left, slot)
    }
    _ => false,
  }
}

impl ReadableChoices<'_> {
  // A fresh binding can use its first update as the initializer. Keep
  // the first write's declaration site. A callback could see the old
  // value of a captured binding while the update is evaluated.
  fn initialize_with_update(&self, first: &mut Stmt, next: &Stmt) -> bool {
    let Some(ScalarWrite { slot, value, .. }) = scalar_write(first) else {
      return false;
    };
    if self.reserved.contains(slot) || value.reads().contains(slot) {
      return false;
    }
    let Some(update) = scalar_write(next) else {
      return false;
    };
    if update.slot != slot
      || !update.value.reads().contains(slot)
      || needs_reference(value) && !retains_value(update.value, slot, false, false)
    {
      return false;
    }
    let mut candidate = Stmt::assign(vec![Reg(slot)], vec![update.value.clone()]);
    if !self.readability.allows_inline(&mut candidate, slot, value)
      || !substitute_single_read(&mut candidate, slot, value, self.observable)
    {
      return false;
    }
    let Stmt::Set(_, mut result) = candidate else {
      unreachable!()
    };
    crate::simplify::simplify_expr(
      &mut result[0],
      self.observable,
      &self.function.constants,
      OptimizationLevel::Readable,
    );
    if !crate::render::fits_expression(&result[0])
      || !compact_result(&result[0], &self.function.constants)
    {
      return false;
    }
    let Stmt::Set(_, values) = first else {
      unreachable!()
    };
    *values = result;
    true
  }

  pub(super) fn combine_updates(mut self, body: &mut Vec<Stmt>) {
    body.dedup_by(|next, first| {
      let merged = self.initialize_with_update(first, next);
      // Keep later updates to the same binding as separate statements.
      self.reserved |= first.free_registers();
      merged
    });
  }

  // Preserve groups such as "local x, y = p.x, p.y" when a return
  // uses both names. The two writes can be in different lexical blocks.
  fn grouped(&self, write: &ScalarWrite<'_>, values: &[Expr]) -> bool {
    if write.slot <= self.function.incoming_registers() {
      return false;
    }
    let prior = write.slot - 1;
    if write.value.reads().contains(prior) || !values.iter().any(|e| e.reads().contains(prior)) {
      return false;
    }
    let locals = &self.function.locals;
    if write.value.binding_field().is_some() {
      return true;
    }
    write.end.is_some_and(|pc| {
      locals
        .windows(2)
        .any(|pair| pair[0].1 == pc as u64 && pair[1].1 == pc as u64)
    })
  }

  // The last assignment can feed any single, unconditionally evaluated
  // operand in the return. Keep the call's own scalar or open result mode.
  fn inline_write(&self, write: ScalarWrite<'_>, ret: &mut Stmt) -> bool {
    let ScalarWrite { slot, value, .. } = write;
    if self.observable.contains(slot) || !self.readability.allows_inline(ret, slot, value) {
      return false;
    }
    let Stmt::Return { values, site } = ret else {
      return false;
    };
    let Some(position) = values.iter().position(|e| e.reads().contains(slot)) else {
      return false;
    };
    // Keep names in longer lists. A pair such as "return ok, value"
    // still leaves the second result easy to identify.
    if position > 0 && values.len() > 2 {
      return false;
    }
    if needs_reference(value) {
      // A single open result is still a normal call when an active
      // to-be-closed local must be released after the call returns.
      let tail = matches!(values.as_slice(), [Spread(_)])
        && site
          .as_ref()
          .and_then(|site| site.instructions(&self.function.code))
          .and_then(|words| words.last())
          .is_some_and(|word| crate::bytecode::fields(*word).0 == crate::bytecode::Op::TailCall);
      let result = &values[position];
      let later = values[position + 1..].iter().any(|later| !later.inert());
      if !retains_value(result, slot, later, tail) {
        return false;
      }
    }
    let simple = position == 0 && direct_operand(&values[0], slot);
    if self.grouped(&write, values) || !simple && matches!(value, Binary("and" | "or", ..)) {
      return false;
    }
    let mut candidate = Stmt::synthetic_return(values.clone());
    if !substitute_single_read(&mut candidate, slot, value, self.observable) {
      return false;
    }
    let Stmt::Return { values: result, .. } = &candidate else {
      unreachable!()
    };
    if !self.allows_return(&result[position])
      || (!simple && !compact_result(&result[position], &self.function.constants))
    {
      return false;
    }
    *ret = candidate;
    true
  }

  // Every path must either leave the function or supply exactly one
  // value for this return. Check every arm before changing any of them.
  pub(super) fn forward_result(&self, body: &mut Vec<Stmt>, following: &mut Option<Stmt>) {
    let Some((last, prefix)) = body.split_last_mut() else {
      return;
    };
    if let Some(write) = scalar_write(last) {
      if following
        .as_mut()
        .is_some_and(|ret| self.inline_write(write, ret))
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
      scalar_write(statement).is_some_and(
        |ScalarWrite {
           slot: dst, value, ..
         }| { dst == *slot && !value.reads().contains(*slot) && self.allows_return(value) },
      )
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
