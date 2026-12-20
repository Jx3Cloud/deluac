//! Forward scalar writes to their only use without moving earlier effects.
use super::{returned_value, Live, ReadableChoices};
use crate::ir::{Expr, Stmt};
use crate::simplify::references::{
  fits_call_frame, keeps_evaluation, needs_reference, retains_value,
};
use crate::simplify::{
  operand_frame_base, propagation::substitute_single_read, readability::compact_result,
};
use crate::source::OptimizationLevel;
use Expr::*;

mod copies;

struct ScalarWrite<'a> {
  slot: usize,
  value: &'a Expr,
  end: Option<usize>,
}

impl ScalarWrite<'_> {
  // Forwarding a call as the first result keeps its original base.
  // The callee, receiver and arguments may already require the
  // highest slot of a later return, even when the last argument
  // supplies an open list of results.
  fn reserves_frame(&self, results: &[Expr], top: usize) -> bool {
    let [Reg(r) | RetainedLocal(r), rest @ ..] = results else {
      return false;
    };
    if *r != self.slot || !rest.iter().all(Expr::inert) {
      return false;
    }
    match self.value {
      Call(_, args, base) => *base == self.slot && base + 1 + args.len() >= top,
      Method(_, _, args, base) => *base == self.slot && base + 2 + args.len() >= top,
      _ => false,
    }
  }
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

// "return resolve(key) or fallback" needs a result above the
// named local only if the call cannot be forwarded. Its argument
// already reserved that slot in either case.
pub(super) fn call_reserves_result(prior: Option<&Stmt>, result: &Expr, slot: usize) -> bool {
  prior.and_then(scalar_write).is_some_and(|write| {
    write.slot == slot && write.reserves_frame(std::slice::from_ref(result), slot + 2)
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
  // A call or lookup tested once can run directly in the guard.
  // Both exits must be final. Another call or a lookup in a return can
  // still observe the reference held in the original local.
  pub(super) fn forward_test(&self, body: &mut Vec<Stmt>, following: &[Stmt]) {
    let [prefix @ .., first, branch] = body.as_mut_slice() else {
      return;
    };
    let Stmt::If(test, yes, no) = &*branch else {
      return;
    };
    let Some(ScalarWrite { slot, value, .. }) = scalar_write(first) else {
      return;
    };
    let returns = |arm: &[Stmt]| {
      let exits = if arm.is_empty() { following } else { arm };
      let [Stmt::Return { values, .. }] = exits else {
        return false;
      };
      values.iter().all(|v| {
        !v.reads().contains(slot)
          && (v.callback_free() || matches!(v, Spread(inner) if matches!(**inner, Varargs)))
      })
    };
    if !(matches!(value, Call(.., base) | Method(.., base) if *base == slot)
      || matches!(value, Field(..)))
      || !super::guards::direct(test)
      || !test.callback_free()
      || (self.reserved | self.observable).contains(slot)
      || self.observed_stack_limit().is_some()
      || value.reads().contains(slot)
      || !returns(yes)
      || !returns(no)
      || prefix.iter().any(|s| s.free_registers().contains(slot))
      || !compact_result(value, &self.function.constants)
      || !self.readability.allows_inline(branch, slot, value)
      || !substitute_single_read(branch, slot, value, self.observable)
    {
      return;
    }
    branch.absorb_write(first);
    body.remove(body.len() - 2);
  }

  // A fresh binding can use its first update as the initializer. Keep
  // the first write's declaration site. A callback could see the old
  // value of a captured binding while the update is evaluated.
  fn initialize_with_update(&self, first: &mut Stmt, next: &Stmt) -> bool {
    let Some(ScalarWrite { slot, value, .. }) = scalar_write(first) else {
      return false;
    };
    if (self.reserved | self.observable).contains(slot) || value.reads().contains(slot) {
      return false;
    }
    let Some(update) = scalar_write(next) else {
      return false;
    };
    if update.slot != slot
      || keeps_evaluation(first, slot, next, Live::EMPTY, None, self.evaluation, &[])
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
    crate::simplify::expressions::simplify_operand(
      &mut result[0],
      self.observable,
      &self.function.constants,
      OptimizationLevel::Readable,
      self.evaluation.method_bases,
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

  // A leading literal initializes the first slot and leaves the rest
  // nil. Keep their order even when a closure captures one of the
  // later slots. Moving a call or a lookup could expose the old nil.
  pub(super) fn initialize_nil(&self, first: &mut Stmt, mut rest: &mut [Stmt]) {
    let Stmt::Set(targets, values) = first else {
      return;
    };
    let ([Reg(slot), ..], [value @ Nil]) = (targets.as_slice(), values.as_mut_slice()) else {
      return;
    };
    if self.reserved.contains(*slot)
      || targets.declares_globals
      || !targets.attributes.is_empty()
      || !targets.iter().zip(*slot..).all(|(to, r)| *to == Reg(r))
    {
      return;
    }
    // Declaration recovery can split a full run of writes into locals
    // whose initializers use earlier bindings, as in "a = 5; b = a".
    // Folding only the first would hide that run.
    if targets.len() > 1
      && rest.get(..targets.len()).is_some_and(|writes| {
        writes.iter().zip(*slot..).all(|(stmt, r)| {
          scalar_write(stmt).is_some_and(|write| write.slot == r && write.value.callback_free())
        })
      })
    {
      return;
    }
    while let Some((stmt, tail)) = rest.split_first_mut() {
      rest = tail;
      if let Stmt::Locals(slots, inner, crate::ir::LocalScopeEnd::Inferred) = stmt {
        if slots.contains(*slot) {
          return;
        }
        rest = inner;
        continue;
      }
      if stmt.closure_initializer().is_some() && !stmt.free_registers().contains(*slot) {
        continue;
      }
      let Some(write) = scalar_write(stmt) else {
        return;
      };
      if write.slot == *slot && matches!(write.value, K(_) | Bool(_)) {
        *value = write.value.clone();
        *stmt = Stmt::Empty;
      }
      return;
    }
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
    if !self.readability.allows_inline(ret, slot, value) {
      return false;
    }
    let Stmt::Return { values, site } = ret else {
      return false;
    };
    // A return can set the frame size seen by a metamethod in a
    // different arm, even when this arm runs no metamethod itself.
    if let Some((site, pc)) = site.as_ref().zip(
      self
        .choice_frame
        .and_then(|f| f.last_reachable_reservation.or(f.last_reservation)),
    ) {
      let replaces_peak = site.base > slot && site.range().contains(&pc)
        || site.base == slot
          && matches!(value, Reg(_) | RetainedLocal(_))
          && write.end == Some(pc + 1);
      if replaces_peak
        && self
          .observed_stack_limit()
          .is_some_and(|top| !write.reserves_frame(values, top))
        && !(site.base == slot + 1 && fits_call_frame(value, values, slot))
      {
        return false;
      }
    }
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

  // Even a layout-preserving function can return the initializer of
  // its last local directly. Both forms put the sole result in the first
  // free slot. The value can reuse the first slot of its own operands,
  // or the implicit return can identify the final local. A short circuit selects
  // one result in the return slot unless lowering identified a write
  // to an existing local and marked the read as RetainedLocal.
  fn in_place(
    &self,
    prefix: &[Stmt],
    write: ScalarWrite<'_>,
    base: Option<usize>,
    ret: &Stmt,
  ) -> bool {
    let ScalarWrite { slot, value, end } = write;
    let Stmt::Return {
      values,
      site: Some(site),
    } = ret
    else {
      return false;
    };
    // A constructor can own field stores after its NEWTABLE. The
    // recorded write then ends before the last field has been added.
    let constructor = matches!(value, Table { base, copied_to: None, .. } if *base == slot);
    let adjacent =
      end.is_some_and(|end| end == site.range().start || constructor && end < site.range().start);
    // A hidden vararg slot counts towards the first free register even
    // though it is excluded from the set of nameable return locals.
    let frame = site.reserved | Live::below(self.function.incoming_registers());
    adjacent
      && matches!(values.as_slice(), [Reg(r) | RetainedLocal(r)] if *r == slot)
      && site.base == slot
      && (base == Some(slot)
        || frame == Live::below(slot + 1)
        || matches!(values.as_slice(), [Reg(_)]) && matches!(value, Binary("and" | "or", ..)))
      && !self.reserved.contains(slot)
      && !value.reads().contains(slot)
      && !matches!(
        value,
        Reg(_)
          | RetainedLocal(_)
          | Table {
            copied_to: Some(_),
            ..
          }
      )
      && !prefix.iter().any(|s| s.free_registers().contains(slot))
      && self.allows_return(value)
  }

  // Every path must either leave the function or supply exactly one
  // value for this return. Check every arm before changing any of them.
  pub(super) fn forward_result(&self, body: &mut Vec<Stmt>, following: &mut Option<Stmt>) {
    if let Some(ret) = following {
      self.forward_aliases(body, ret);
    }
    let Some((last, prefix)) = body.split_last_mut() else {
      return;
    };
    if let Some(write) = scalar_write(last) {
      let Some(ret) = following else { return };
      if self.observable.contains(write.slot) {
        if matches!(&*last, Stmt::Set(to, _) if to.declaration.is_some())
          || !self.in_place(prefix, write, operand_frame_base(last), ret)
        {
          return;
        }
        ret.absorb_write(last);
        let (Stmt::Set(_, from), Stmt::Return { values, .. }) = (last, ret) else {
          unreachable!()
        };
        *values = std::mem::take(from);
      } else if keeps_evaluation(
        last,
        write.slot,
        ret,
        Live::EMPTY,
        None,
        self.evaluation,
        prefix,
      ) || !self.inline_write(write, ret)
      {
        return;
      }
      body.pop();
      return;
    }
    let Some(result) = returned_value(following.as_slice()) else {
      return;
    };
    let (Reg(slot) | RetainedLocal(slot)) = result else {
      return;
    };
    if (self.reserved | self.observable).contains(*slot) {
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
    // Dropping a default can move evaluation of a test down into
    // its register, even when the copied value is itself stable.
    if explicit
      && matches!(following.as_ref(), Some(Stmt::Return { site: Some(site), .. })
      if site.after_observer(self.evaluation.frames))
    {
      return;
    }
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
