//! Simplify writes to existing locals without changing their lifetimes.
use crate::bytecode::{Arity, Operand, Operation, RegisterValue, Store};
use crate::ir::{Expr, Lift, Stmt};
use crate::registers::{slot, Registers};

pub(in crate::ir::prototype) fn discard_scalar_updates(
  lift: &Lift<'_>,
  body: &mut Vec<Stmt>,
  cells: Registers,
) {
  if Stmt::any_in(body, |stmt| {
    matches!(stmt, Stmt::Label(_) | Stmt::Goto { .. })
  }) {
    return;
  }
  let protected = cells | lift.all_captures;
  Updates { lift, protected }.block(body, Scalars::default());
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

// Both choices require a single, unmodified register copy. A
// declaration or a checked global can have its own side effects.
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
  protected: Registers,
}

#[derive(Clone, Copy, Default)]
struct Scalars {
  slots: Registers,
  next: usize,
}

impl Scalars {
  // An intervening operand can re-use a local's slot even when it
  // no longer appears in the reconstructed statements.
  fn advance(&mut self, lift: &Lift<'_>, end: usize) {
    if self.next > end {
      self.slots = Registers::EMPTY;
    }
    while self.next < end && self.slots != Registers::EMPTY {
      let Some(step) = lift.graph.at(self.next) else {
        self.slots = Registers::EMPTY;
        break;
      };
      self.slots &= !step.possible_writes();
      match step.operation {
        Operation::Call { callee: base, .. }
        | Operation::IteratorStep { base, .. }
        | Operation::Close(base) => self.slots &= Registers::below(base),
        _ => {}
      }
      self.next = step.end;
    }
  }
}

impl Updates<'_, '_> {
  // Require one surviving literal write to exactly this register. A
  // folded expression or an omitted operand can have different effects.
  fn literal(&self, stmt: &Stmt) -> Option<(usize, usize)> {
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
    (span.len() == 1
      && step.fallthrough_writes() == Some(slot(*r))
      && super::layout::same_literal(step.operation, value))
    .then_some((*r, span.start))
  }

  // Only the bindings of the enclosing block can dominate an arm.
  // A loop can arrive with a different value on each iteration.
  fn block(&self, body: &mut Vec<Stmt>, mut known: Scalars) {
    body.retain_mut(|stmt| {
      match stmt {
        Stmt::If(_, yes, no) => {
          self.block(yes, known);
          self.block(no, known);
        }
        Stmt::ElseIf(arms, tail) => {
          for (_, arm) in arms {
            self.block(arm, known);
          }
          self.block(tail, known);
        }
        Stmt::Locals(_, inner, _)
        | Stmt::For(_, _, inner, _)
        | Stmt::Each(_, _, _, inner, _)
        | Stmt::Repeat(inner, ..) => self.block(inner, Scalars::default()),
        Stmt::While(setup, _, inner, ..) => {
          self.block(setup, Scalars::default());
          self.block(inner, Scalars::default());
        }
        Stmt::Set(..) => {
          if let Some((r, pc)) = self.literal(stmt) {
            known.advance(self.lift, pc);
            let redundant = known.slots.contains(r) && !self.lift.live_at(pc + 1).contains(r);
            known.slots |= slot(r);
            known.next = pc + 1;
            return !redundant;
          }
          return true;
        }
        Stmt::Call { .. } => return true,
        _ => {}
      }
      known = Scalars::default();
      true
    });
  }
}
