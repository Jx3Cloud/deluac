//! Check whether the simplified body still releases each reference in time.
use crate::bytecode::{Operand, Operation, RegisterValue};
use crate::ir::{Expr, Lift, Stmt};
use crate::registers::{slot, Registers};

// A live initializer can survive simplification. Only retry if a write
// actually vanished or an earlier result can occupy a different slot.
pub(super) fn lost(lift: &Lift<'_>, body: &[Stmt], mut pending: Vec<(usize, Registers)>) -> bool {
  let bound = Registers::below(lift.f.incoming_registers());
  if displaced(lift, body, bound, Registers::EMPTY) {
    return true;
  }
  if pending.is_empty() {
    return false;
  }
  Stmt::visit(body, |stmt| {
    let Stmt::Set(to, values) = stmt else {
      return;
    };
    let Some(span) = to.range() else {
      return;
    };
    let at = pending.partition_point(|&(pc, _)| pc < span.start);
    if pending.get(at).is_none_or(|(pc, _)| *pc >= span.end) {
      return;
    }
    let kept = to
      .iter()
      .fold(Registers::EMPTY, |regs, target| match target {
        Expr::Reg(r) | Expr::RetainedLocal(r) => regs | slot(*r),
        _ => regs,
      });
    // A literal in the middle of a parallel assignment remains in
    // its temporary slot until all expressions have been evaluated.
    let base = to.temporary_base(values);
    for (pc, slots) in pending[at..]
      .iter_mut()
      .take_while(|(pc, _)| *pc < span.end)
    {
      *slots &= !kept;
      if let Some((base, step)) = base.zip(lift.graph.at(*pc)) {
        for r in (*slots & !Registers::below(base)).iter() {
          let i = r - base;
          if i + 1 < values.len() && same_literal(step.operation, &values[i]) {
            *slots &= !slot(r);
          }
        }
      }
    }
  });
  pending.iter().any(|&(_, slots)| slots != Registers::EMPTY)
}

pub(super) fn same_literal(op: Operation, value: &Expr) -> bool {
  match (op, value) {
    (Operation::Clear { .. }, Expr::Nil) => true,
    (
      Operation::Load {
        value: RegisterValue::Constant(k),
        ..
      },
      Expr::K(index),
    ) => k == *index,
    (
      Operation::Load {
        value: RegisterValue::Boolean(b),
        ..
      },
      Expr::Bool(truth),
    ) => b == *truth,
    _ => false,
  }
}

// Folding an operand below a call or lookup shifts its destination.
// A later frame reusing the original slot can then retain a different
// object. Carry the outer bindings into each arm, including loop controls.
fn displaced(
  lift: &Lift<'_>,
  body: &[Stmt],
  mut bound: Registers,
  mut affected: Registers,
) -> bool {
  let mut stores = StoredValues::default();
  for stmt in body {
    if stores.conflicts(stmt) {
      return true;
    }
    stores.record(lift, stmt);
    if affected != Registers::EMPTY {
      let base = crate::simplify::operand_frame_base(stmt).or_else(|| match stmt {
        Stmt::Return { values, .. } => values.first()?.frame_base(),
        _ => None,
      });
      let inert = matches!(stmt, Stmt::Return { values, .. } if values.iter().all(|v|
        matches!(v, Expr::Reg(_) | Expr::RetainedLocal(_) | Expr::K(_) | Expr::Bool(_)
          | Expr::Nil | Expr::Up(_) | Expr::TableUpvalue(_) | Expr::Closure { .. })));
      if !inert && base.is_some_and(|r| affected & !Registers::below(r) != Registers::EMPTY) {
        return true;
      }
    }
    let check = |inner: &[Stmt]| displaced(lift, inner, bound, affected);
    let lost = match stmt {
      Stmt::For(first, _, inner, _) => {
        displaced(lift, inner, Registers::below(*first + 1), affected)
      }
      Stmt::Each(first, count, _, inner, _) => {
        displaced(lift, inner, Registers::below(*first + count), affected)
      }
      Stmt::If(_, a, b) | Stmt::While(a, _, b, ..) => check(a) || check(b),
      Stmt::ElseIf(arms, tail) => check(tail) || arms.iter().any(|(_, b)| check(b)),
      Stmt::Locals(_, inner, _) | Stmt::Repeat(inner, ..) => check(inner),
      _ => false,
    };
    if lost {
      return true;
    }
    affected |= exposed_result(lift, stmt, bound);
    bound |= stmt.free_registers();
  }
  false
}

// A table may hold weak values or route the assignment through
// __newindex. Its source register can be the last strong reference.
// The next operand frame tells which side of the local boundary
// that register must be on.
#[derive(Default)]
struct StoredValues {
  locals: Registers,
  temporaries: Registers,
}

impl StoredValues {
  fn conflicts(&mut self, stmt: &Stmt) -> bool {
    if self.locals | self.temporaries == Registers::EMPTY {
      return false;
    }
    if let Some(base) =
      crate::simplify::operand_frame_base(stmt).or_else(|| crate::simplify::branch_frame(stmt))
    {
      let below = Registers::below(base);
      // A local above the boundary will survive too long. An inlined
      // result below it may disappear before the next callback.
      let conflict =
        self.locals & !below != Registers::EMPTY || self.temporaries & below != Registers::EMPTY;
      self.temporaries = Registers::EMPTY;
      return conflict;
    }
    // An intervening declaration can reuse a temporary directly.
    if let Some(slots) = stmt.local_initializer() {
      self.temporaries &= !slots;
    }
    false
  }

  fn record(&mut self, lift: &Lift<'_>, stmt: &Stmt) {
    if let Stmt::If(_, yes, no) = stmt {
      // A single store in an arm can still read the enclosing local.
      for arm in [yes, no] {
        if let [inner @ Stmt::Set(..)] = arm.as_slice() {
          self.record(lift, inner);
        }
      }
      return;
    }
    let Stmt::Set(to, values) = stmt else { return };
    let ([Expr::Field(..)], [value]) = (to.as_slice(), values.as_slice()) else {
      return;
    };
    let Some(r) = store_source(lift, stmt) else {
      return;
    };
    if r < lift.f.incoming_registers() {
      return;
    }
    match value {
      Expr::Reg(index) | Expr::RetainedLocal(index) if *index == r => self.locals |= slot(r),
      Expr::Field(..) | Expr::Call(..) | Expr::Method(..) => self.temporaries |= slot(r),
      _ => {}
    }
  }
}

// A folded store no longer has a local on the left. Its final
// bytecode instruction still records the input register.
fn store_source(lift: &Lift<'_>, stmt: &Stmt) -> Option<usize> {
  let Stmt::Set(to, _) = stmt else { return None };
  let pc = to.range()?.clone().next_back()?;
  let Operation::Store(store) = lift.graph.at(pc)?.operation else {
    return None;
  };
  let Operand::Register(r) = store.value() else {
    return None;
  };
  Some(r)
}

fn exposed_result(lift: &Lift<'_>, stmt: &Stmt, bound: Registers) -> Registers {
  let Stmt::Set(to, values) = stmt else {
    return Registers::EMPTY;
  };
  if !matches!(
    values.as_slice(),
    [Expr::Call(..) | Expr::Method(..) | Expr::Field(..)]
  ) {
    return Registers::EMPTY;
  }
  let gap = |base| Registers::below(base) & !bound != Registers::EMPTY;
  if let Some(slots) = stmt.local_initializer() {
    let uncaptured = slots & !lift.all_captures;
    if slots.iter().next().is_some_and(gap) {
      return uncaptured;
    }
    return to.range().map_or(Registers::EMPTY, |span| {
      uncaptured & !lift.live_at(span.end)
    });
  }
  if let Some(base) = store_source(lift, stmt) {
    if gap(base) || bound.contains(base) {
      return slot(base);
    }
  }
  Registers::EMPTY
}
