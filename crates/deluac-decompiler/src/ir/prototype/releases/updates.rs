//! Simplify writes to existing locals without changing their lifetimes.
mod dead;

use super::values::{Known, Value};
use crate::bytecode::{Arity, Operand, Operation, RegisterValue, Store};
use crate::ir::{Condition, Expr, Lift, Stmt};
use crate::registers::{slot, Registers};

pub(in crate::ir::prototype) fn discard_redundant_updates<'code>(
  lift: &Lift<'code>,
  body: &mut Vec<Stmt>,
  cells: Registers,
  plan: &super::ReleasePlan,
  callers: &super::Callers<'code>,
) {
  if Stmt::any_in(body, |stmt| {
    matches!(stmt, Stmt::Label(_) | Stmt::Goto { .. })
  }) {
    return;
  }
  let protected = cells | lift.all_captures;
  let mut updates = Updates {
    lift,
    callers,
    protected,
    observes_top: plan
      .choice_frame
      .is_some_and(|frame| frame.observes_temporary),
    discard_dead: lift.optimization == crate::source::OptimizationLevel::Roundtrip,
    shared: Default::default(),
  };
  updates.discard_overwritten(body);
  updates.block(body, Known::default());
  updates.discard_parameter_copies(body, plan.anchored);
}

// If the next operand reuses this slot, it did not remain a local.
// An immediate copy to an existing binding still uses one call result.
pub(super) fn reused_call_result(lift: &Lift<'_>, pc: usize, source: usize) -> bool {
  let Some(call) = pc.checked_sub(1).and_then(|prev| lift.graph.at(prev)) else {
    return false;
  };
  matches!(call.operation, Operation::Call { callee, results: Arity::Fixed(1), .. }
    if callee == source)
    && lift.graph.value_destination(pc + 1) == Some(source)
}

// A later local can occupy the result slot and even be captured.
// That does not require giving a name to the earlier call result.
pub(in crate::ir::prototype) fn fold_register_copies(
  lift: &Lift<'_>,
  body: &mut Vec<Stmt>,
  incoming: Registers,
  cells: Registers,
) {
  let mut bound = incoming;
  let mut reserved_top = 0;
  body.dedup_by(|next, current| {
    if let Some(value) = returned_copy(lift, current, next, bound, cells, reserved_top) {
      next.absorb_write(current);
      let Stmt::Return { values, .. } = next else {
        unreachable!()
      };
      values[0] = value;
      std::mem::swap(current, next);
      return true;
    }
    if can_forward(lift, current, next, bound, cells).is_some() {
      next.absorb_write(current);
      let (Stmt::Set(from, _), Stmt::Set(to, _)) = (current, next) else {
        unreachable!()
      };
      std::mem::swap(from, to);
      return true;
    }
    if matches!(
      current,
      Stmt::Label(_) | Stmt::Close { .. } | Stmt::Goto { .. }
    ) {
      bound = incoming;
      reserved_top = 0;
    } else {
      if let Some(top) = reserved_by_write(lift, current, bound) {
        reserved_top = reserved_top.max(top);
      }
      bound |= current.local_initializer().unwrap_or_default();
    }
    false
  });
}

// A call initializer reserves space for its arguments. A computed
// field value also needs a register above the active locals. Literal
// values and copies can be stored directly, even without that slot.
fn reserved_by_write(lift: &Lift<'_>, stmt: &Stmt, bound: Registers) -> Option<usize> {
  let Stmt::Set(to, values) = stmt else {
    return None;
  };
  let [value] = values.as_slice() else {
    return None;
  };
  match value {
    Expr::Call(_, args, base) if stmt.call_initializer().is_some() => {
      return Some(base + 1 + args.len());
    }
    Expr::Method(_, _, args, base) if stmt.call_initializer().is_some() => {
      return Some(base + 2 + args.len());
    }
    Expr::Field(..)
    | Expr::Closure { .. }
    | Expr::Table { .. }
    | Expr::Call(..)
    | Expr::Method(..) => {}
    _ => return None,
  }
  let [Expr::Field(owner, key)] = to.as_slice() else {
    return None;
  };
  let (Expr::Reg(table) | Expr::RetainedLocal(table)) = owner.as_ref() else {
    return None;
  };
  if !matches!(
    key.as_ref(),
    Expr::K(_) | Expr::Reg(_) | Expr::RetainedLocal(_)
  ) {
    return None;
  }
  let pc = to.range()?.end.checked_sub(1)?;
  let Operation::Store(Store::Field {
    table: receiver,
    value: Operand::Register(src),
    ..
  }) = lift.graph.at(pc)?.operation
  else {
    return None;
  };
  (*table == receiver
    && bound.contains(receiver)
    && bound == Registers::below(src)
    && to.temporary_base(values) == Some(src))
  .then_some(src + 1)
}

// Only a single, unmodified register copy qualifies. A declaration
// or a checked global can have its own side effects.
struct RegisterCopy {
  pc: usize,
  source: usize,
  destination: usize,
}

impl RegisterCopy {
  fn read(lift: &Lift<'_>, stmt: &Stmt) -> Option<Self> {
    let Stmt::Set(to, from) = stmt else {
      return None;
    };
    let ([Expr::Reg(dst)], [Expr::Reg(src) | Expr::RetainedLocal(src)]) =
      (to.as_slice(), from.as_slice())
    else {
      return None;
    };
    let span = to.range()?;
    if span.len() != 1
      || !to.attributes.is_empty()
      || to.declares_globals
      || to.declaration.is_some()
    {
      return None;
    }
    let pc = span.start;
    let Operation::Load {
      destination,
      value: RegisterValue::Copy(source),
    } = lift.graph.at(pc)?.operation
    else {
      return None;
    };
    ((destination, source) == (*dst, *src)).then_some(Self {
      pc,
      source,
      destination,
    })
  }
}

// The final MOVE to a fresh slot can be the only reason the function
// needs that slot. A call or field store can reserve it earlier. Stay
// in the outer block, where the caller ruled out closing callbacks.
fn returned_copy(
  lift: &Lift<'_>,
  current: &Stmt,
  next: &Stmt,
  bound: Registers,
  cells: Registers,
  reserved_top: usize,
) -> Option<Expr> {
  let Stmt::Return {
    site: Some(site),
    values,
  } = next
  else {
    return None;
  };
  let [Expr::Reg(result)] = values.as_slice() else {
    return None;
  };
  let RegisterCopy {
    pc,
    source,
    destination,
  } = RegisterCopy::read(lift, current)?;
  (destination == *result
    && destination == site.base
    && source < destination
    && destination < reserved_top
    && bound.contains(source)
    && !(bound | cells | lift.all_captures).contains(destination)
    && pc + 1 == site.range().start
    && !lift.has_external_entry(pc, site.range().end))
  .then_some(Expr::RetainedLocal(source))
}

fn can_forward(
  lift: &Lift<'_>,
  stmt: &Stmt,
  next: &Stmt,
  bound: Registers,
  cells: Registers,
) -> Option<()> {
  let Stmt::Set(from, _) = stmt else {
    return None;
  };
  let RegisterCopy {
    pc,
    source,
    destination,
  } = RegisterCopy::read(lift, next)?;
  if destination >= source
    || !bound.contains(destination)
    || (bound | cells).contains(source)
    || stmt.call_initializer()? != slot(source)
    || !from.attributes.is_empty()
    || from.declares_globals
    || from.declaration.is_some()
  {
    return None;
  }
  let span = from.range()?;
  (span.end == pc
    && reused_call_result(lift, pc, source)
    && !lift.live_at(pc + 1).contains(source)
    && !lift.captured_at(pc).contains(source)
    && !lift.has_external_entry(span.start, pc + 1))
  .then_some(())
}

struct Updates<'a, 'code> {
  lift: &'a Lift<'code>,
  callers: &'a super::Callers<'code>,
  protected: Registers,
  observes_top: bool,
  discard_dead: bool,
  // A dominating literal can cover writes in several nested arms.
  shared: std::collections::BTreeMap<(usize, usize), Vec<usize>>,
}

// Calling a local with direct arguments overwrites this entire range
// before user code can run. Even a global lookup can invoke __index.
fn direct_call_frame(stmt: &Stmt) -> Option<(usize, Registers)> {
  let Stmt::Call {
    base,
    expression: Expr::Call(callee, args, _),
  } = stmt
  else {
    return None;
  };
  (matches!(**callee, Expr::Reg(_) | Expr::RetainedLocal(_))
    && args.iter().all(|arg| {
      matches!(
        arg,
        Expr::Reg(_) | Expr::RetainedLocal(_) | Expr::K(_) | Expr::Nil | Expr::Bool(_)
      )
    }))
  .then(|| {
    (
      *base,
      crate::registers::range(*base, *base + 1 + args.len()),
    )
  })
}

impl Updates<'_, '_> {
  // Accept only a single store that still has the original operands.
  // An inferred declaration or a folded expression is not a copy.
  fn direct(&self, stmt: &Stmt) -> Option<(usize, usize, Value)> {
    if let Some(copy) = RegisterCopy::read(self.lift, stmt) {
      return (!self.protected.contains(copy.source) && !self.protected.contains(copy.destination))
        .then_some((copy.destination, copy.pc, Value::Copy(copy.source)));
    }
    let Stmt::Set(to, values) = stmt else {
      return None;
    };
    let ([Expr::Reg(r)], [value]) = (to.as_slice(), values.as_slice()) else {
      return None;
    };
    if self.protected.contains(*r) || to.declares_globals || !to.attributes.is_empty() {
      return None;
    }
    let span = to.range()?;
    let step = self.lift.graph.at(span.start)?;
    if span.len() != 1
      || step.fallthrough_writes() != Some(slot(*r))
      || !super::layout::same_literal(step.operation, value)
    {
      return None;
    }
    let value = Value::literal(value, &self.lift.f.constants)?;
    Some((*r, span.start, value))
  }

  // A logical update such as a = a or b is redundant when both
  // operands already denote exactly the value in a. Accept only tests
  // and values that never read a table or invoke a callback.
  fn same_value(&self, known: &Known, expr: &Expr, value: Value) -> bool {
    match expr {
      Expr::Nil => value == Value::Nil,
      Expr::Bool(b) => value == Value::Bool(*b),
      Expr::K(k) => value == Value::Constant(*k),
      Expr::Reg(r) | Expr::RetainedLocal(r) => {
        !self.protected.contains(*r) && known.value(*r) == value
      }
      Expr::Binary("and" | "or", a, b, None) => {
        self.same_value(known, a, value) && self.same_value(known, b, value)
      }
      _ => false,
    }
  }

  fn unchanged_group(&self, known: &mut Known, stmt: &Stmt, next: Option<&Stmt>) -> Option<()> {
    let Stmt::Set(to, values) = stmt else {
      return None;
    };
    if to.len() != values.len()
      || to.is_empty()
      || to.declaration.is_some()
      || to.declares_globals
      || !to.attributes.is_empty()
    {
      return None;
    }
    let span = to.range()?;
    let logical = matches!(values.as_slice(), [Expr::Binary("and" | "or", ..)]);
    if !logical && to.len() < 2 {
      return None;
    }
    known.advance(self.lift, span.start);
    let mut dest = Registers::EMPTY;
    for (target, source) in to.iter().zip(values) {
      let r = match target {
        Expr::RetainedLocal(r) => *r,
        Expr::Reg(r) if logical => *r,
        _ => return None,
      };
      if (dest | self.protected).contains(r) || !self.same_value(known, source, known.value(r)) {
        return None;
      }
      dest |= slot(r);
    }
    if self.lift.has_external_entry(span.start, span.end) {
      return None;
    }
    let written = self.lift.graph.possible_writes(span.clone())?;
    if written & dest != dest {
      return None;
    }
    let extra = written & !dest;
    if extra != Registers::EMPTY {
      // Staging several right-hand sides can release a weak reference.
      // Require the next call to overwrite the same slots with its
      // callee and direct arguments before any user code can run.
      let (base, occupies) = direct_call_frame(next?)?;
      if self.discard_dead
        || dest & !Registers::below(base) != Registers::EMPTY
        || extra & !occupies != Registers::EMPTY
      {
        return None;
      }
    }
    Some(())
  }

  // Lua can stage a parallel assignment as MOVE temp, a; MOVE a, temp.
  // The copy back cannot change a. A following frame at temp proves
  // that the scratch slot is not an enclosing local. End it here so
  // the next lookup does not run with an extra live slot.
  fn scratch_copy(&self, first: &Stmt, rest: &[Stmt]) -> Option<(usize, bool)> {
    let [second, later @ ..] = rest else {
      return None;
    };
    let a = RegisterCopy::read(self.lift, first)?;
    let b = RegisterCopy::read(self.lift, second)?;
    let temp = a.destination;
    if temp <= a.source
      || b.source != temp
      || b.destination != a.source
      || a.pc + 1 != b.pc
      || self.protected.contains(a.source)
      || self.protected.contains(temp)
      || self.lift.live_at(b.pc + 1).contains(temp)
      || self.lift.has_external_entry(a.pc, b.pc + 1)
    {
      return None;
    }
    let base = later.iter().find_map(crate::simplify::local_limit)?;
    if base != temp {
      return None;
    }
    let next = self.lift.graph.at(b.pc + 1)?;
    let overwritten = matches!(next.operation,
      Operation::Load {destination, value: RegisterValue::Copy(_) | RegisterValue::Constant(_) | RegisterValue::Boolean(_)} if destination == temp);
    Some((temp, overwritten))
  }

  // A fallback such as opts or {} is always truthy even though its
  // exact value is unknown. Learn this only after all its effects.
  fn record_truth(&self, known: &mut Known, stmt: &Stmt) -> Option<()> {
    let Stmt::Set(to, values) = stmt else {
      return None;
    };
    let ([Expr::Reg(r) | Expr::RetainedLocal(r)], [value]) = (to.as_slice(), values.as_slice())
    else {
      return None;
    };
    if self.protected.contains(*r) || to.declares_globals || !to.attributes.is_empty() {
      return None;
    }
    let span = to.range()?;
    let truth = crate::simplify::fixed_truth(value, &self.lift.f.constants)?;
    if !self.lift.graph.possible_writes(span.clone())?.contains(*r) {
      return None;
    }
    known.advance(self.lift, span.end);
    known.assume_truth(*r, truth);
    Some(())
  }

  fn redundant(&mut self, known: &mut Known, stmt: &Stmt, next: Option<&Stmt>) -> bool {
    let Stmt::Set(to, _) = stmt else {
      return false;
    };
    let Some((dst, pc, incoming)) = self.direct(stmt) else {
      if self.unchanged_group(known, stmt, next).is_some() {
        return true;
      }
      for target in to.iter() {
        if let Expr::Reg(r) | Expr::RetainedLocal(r) = target {
          known.forget(slot(*r));
        }
      }
      self.record_truth(known, stmt);
      return false;
    };
    known.before_store(self.lift, pc);
    let value = known.resolve(incoming);
    let literal = !matches!(incoming, Value::Copy(_));
    let earlier = known.literal_site(dst);
    if to.declaration.is_none() && incoming != Value::Copy(dst) && known.value(dst) == value {
      if let Some(first) = earlier.filter(|_| literal && !self.discard_dead) {
        self.shared.entry((first, dst)).or_default().push(pc);
      }
      return true;
    }
    if self.discard_dead && literal && earlier.is_some() && !self.lift.live_at(pc + 1).contains(dst)
    {
      return true;
    }
    known.store(dst, value, literal.then_some(pc));
    false
  }

  // Removing a whole arm can change the height of an observed
  // frame, even if the arm was unreachable. Learn from a direct test
  // on either edge without erasing protected tests or their operands.
  fn paths(&self, test: &mut Condition, known: &Known) -> (Known, Known) {
    super::local_tests::skip_prefix(self.lift, self.protected, known, test);
    if !test.can_use_arm_frame()
      || !test.callback_free()
      || test.observed_result()
      || test.retains_write()
      || test.jump_literal()
    {
      let sites = if self.discard_dead {
        known.literal_sites()
      } else {
        Known::default()
      };
      return (sites.clone(), sites);
    }
    super::local_tests::refine(self.lift, self.protected, known, test)
      .unwrap_or_else(|| (known.clone(), known.clone()))
  }

  // Removing every action in front of further alternatives would
  // turn the rest of a flat elseif chain into a nested conditional.
  fn arm(&mut self, arm: &mut Vec<Stmt>, entry: Known, more_tests: bool) -> Known {
    if more_tests
      && arm.iter().all(|s| {
        self
          .direct(s)
          .is_some_and(|(dst, _, value)| entry.value(dst) == entry.resolve(value))
      })
    {
      return entry;
    }
    self.block(arm, entry)
  }

  fn next_use(&self, next: Option<&Stmt>) -> Option<usize> {
    match next? {
      Stmt::If(test, ..) => test.test_positions().next(),
      stmt => Some(self.direct(stmt)?.1),
    }
  }

  fn block(&mut self, body: &mut Vec<Stmt>, mut known: Known) -> Known {
    let mut declared = Registers::below(self.lift.f.argument_slots());
    let mut remaining = body.as_mut_slice();
    while let Some((stmt, rest)) = remaining.split_first_mut() {
      remaining = rest;
      super::local_tests::simplify_value(
        self.lift,
        self.protected,
        &known,
        stmt,
        remaining.first(),
      );
      match stmt {
        Stmt::If(test, yes, no) => {
          let (success, failure) = self.paths(test, &known);
          let then_exit = self.arm(
            yes,
            success,
            matches!(no.as_slice(), [Stmt::If(..) | Stmt::ElseIf(..)]),
          );
          let else_exit = self.block(no, failure);
          // A failure guard leaves one path into the rest of this
          // block. Retain its facts until a write invalidates them.
          if no.is_empty() && matches!(yes.last(), Some(Stmt::Return { .. } | Stmt::Break)) {
            known = else_exit;
          } else if yes.is_empty() && matches!(no.last(), Some(Stmt::Return { .. } | Stmt::Break)) {
            known = then_exit;
          } else if let Some(pc) = self.next_use(remaining.first()) {
            let (first, other) = match test.expr {
              Expr::Bool(true) => (then_exit, None),
              Expr::Bool(false) => (else_exit, None),
              _ if matches!(yes.last(), Some(Stmt::Return { .. } | Stmt::Break)) => {
                (else_exit, None)
              }
              _ if matches!(no.last(), Some(Stmt::Return { .. } | Stmt::Break)) => {
                (then_exit, None)
              }
              _ => (then_exit, Some(else_exit)),
            };
            known.join(self.lift, first, other, pc, declared);
          }
          continue;
        }
        Stmt::ElseIf(arms, tail) => {
          let count = arms.len();
          let mut remaining = known.clone();
          for (i, (test, arm)) in arms.iter_mut().enumerate() {
            let (success, failure) = self.paths(test, &remaining);
            self.arm(arm, success, i + 1 < count);
            remaining = failure;
          }
          self.block(tail, remaining);
          continue;
        }
        Stmt::Locals(slots, inner, _) => {
          known.forget(*slots);
          self.block(inner, std::mem::take(&mut known));
        }
        Stmt::For(_, _, inner, _) | Stmt::Each(_, _, _, inner, _) | Stmt::Repeat(inner, ..) => {
          self.block(inner, Known::default());
        }
        Stmt::While(setup, _, inner, ..) => {
          self.block(setup, Known::default());
          self.block(inner, Known::default());
        }
        Stmt::Set(..) => {
          if let Some((temp, overwritten)) = self.scratch_copy(stmt, remaining) {
            let scratch = std::mem::replace(stmt, Stmt::Empty);
            if !overwritten {
              *stmt = Stmt::Locals(
                slot(temp),
                vec![scratch],
                crate::ir::LocalScopeEnd::BeforeReuse,
              );
            }
            known.forget(slot(temp));
            remaining[0] = Stmt::Empty;
            remaining = &mut remaining[1..];
          } else if self.redundant(&mut known, stmt, remaining.first()) {
            *stmt = Stmt::Empty;
          } else {
            declared |= stmt.local_initializer().unwrap_or_default();
          }
          continue;
        }
        Stmt::Call { base, .. } => {
          known.forget(!Registers::below(*base));
          continue;
        }
        _ => {}
      }
      known = Known::default();
    }
    body.retain(|stmt| !matches!(stmt, Stmt::Empty));
    // Keep the release proof attached to the actual surviving store.
    // The final layout check will revalidate its destination and value.
    if !self.shared.is_empty() {
      for stmt in body {
        if let Stmt::Set(to, _) = stmt {
          if let ([Expr::Reg(dst)], Some(site)) = (to.as_slice(), to.range()) {
            if let Some(mut sites) = self.shared.remove(&(site.start, *dst)) {
              to.shared_stores.append(&mut sites);
            }
          }
        }
      }
    }
    known
  }
}
