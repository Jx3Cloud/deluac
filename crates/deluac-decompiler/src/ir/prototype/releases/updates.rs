//! Simplify writes to existing locals without changing their lifetimes.
use crate::bytecode::{Arity, Operation, RegisterValue};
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
pub(in crate::ir::prototype) fn fold_call_copies(
  lift: &Lift<'_>,
  body: &mut Vec<Stmt>,
  incoming: Registers,
  cells: Registers,
) {
  let mut bound = incoming;
  body.dedup_by(|next, current| {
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
    } else {
      bound |= current.local_initializer().unwrap_or_default();
    }
    false
  });
}

fn can_forward(
  lift: &Lift<'_>,
  stmt: &Stmt,
  next: &Stmt,
  bound: Registers,
  cells: Registers,
) -> Option<()> {
  let (Stmt::Set(from, _), Stmt::Set(to, read)) = (stmt, next) else {
    return None;
  };
  let ([Expr::Reg(dest)], [Expr::Reg(tmp) | Expr::RetainedLocal(tmp)]) =
    (to.as_slice(), read.as_slice())
  else {
    return None;
  };
  if *dest >= *tmp
    || !bound.contains(*dest)
    || (bound | cells).contains(*tmp)
    || stmt.call_initializer()? != slot(*tmp)
    || [from, to]
      .into_iter()
      .any(|t| !t.attributes.is_empty() || t.declares_globals || t.declaration.is_some())
  {
    return None;
  }
  let span = to.range()?;
  let pc = span.start;
  let Operation::Load {
    destination,
    value: RegisterValue::Copy(source),
  } = lift.graph.at(pc)?.operation
  else {
    return None;
  };
  (span.len() == 1
    && from.range()?.end == pc
    && (destination, source) == (*dest, *tmp)
    && reused_call_result(lift, pc, source)
    && !lift.live_at(span.end).contains(source)
    && !lift.captured_at(pc).contains(source)
    && !lift.has_external_entry(from.range()?.start, span.end))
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
