//! Check whether the simplified body still releases each reference in time.
use crate::bytecode::{Arity, Operand, Operation, RegisterValue};
use crate::ir::{Expr, Lift, Stmt};
use crate::registers::{slot, Registers};

// Pending writes are sorted by instruction. Only inspect the ones
// covered by the final statement, including its inlined operands.
fn within(
  writes: &mut [(usize, Registers)],
  span: std::ops::Range<usize>,
) -> &mut [(usize, Registers)] {
  let first = writes.partition_point(|&(pc, _)| pc < span.start);
  let rest = &mut writes[first..];
  let n = rest.partition_point(|&(pc, _)| pc < span.end);
  &mut rest[..n]
}

// A live initializer can survive simplification. Only retry if a write
// actually vanished or an earlier result can occupy a different slot.
pub(super) fn lost(
  lift: &Lift<'_>,
  body: &[Stmt],
  mut pending: Vec<(usize, Registers)>,
  observed_calls: Registers,
) -> bool {
  let bound = Registers::below(lift.f.incoming_registers());
  if displaced(lift, body, bound, Registers::EMPTY, observed_calls) {
    return true;
  }
  if pending.is_empty() {
    return false;
  }
  Stmt::visit(body, |stmt| {
    list_writes(lift, stmt, &mut pending);
    // A literal inside a short-circuit return can jump straight to
    // RETURN. A comparison on the other edge cannot observe the write.
    if let Stmt::Return {
      site: Some(site),
      values,
    } = stmt
    {
      // A slot reused for a captured binding needs its original
      // lifetime boundary even when this return exits before the capture.
      if lift.all_captures.contains(site.base)
        || !matches!(values.as_slice(), [Expr::Binary("and" | "or", ..)])
      {
        return;
      }
      for (pc, slots) in within(&mut pending, site.range()) {
        let Some((register, target)) = lift
          .graph
          .at(*pc)
          .and_then(|step| super::literal_successor(lift, step))
        else {
          continue;
        };
        if register == site.base
          && target.end == site.range().end
          && matches!(target.operation, Operation::Return(v)
            if v.first == register && v.count == Arity::Fixed(1))
        {
          *slots &= !slot(register);
        }
      }
      return;
    }
    let Stmt::Set(to, values) = stmt else {
      return;
    };
    // One retained store can release the same slot at several original
    // sites. Recheck both the destination and literal on the final IR.
    if let ([Expr::Reg(r)], [value]) = (to.as_slice(), values.as_slice()) {
      for &pc in &to.shared_stores {
        if lift
          .graph
          .at(pc)
          .is_some_and(|step| same_literal(step.operation, value))
        {
          for (_, slots) in within(&mut pending, pc..pc + 1) {
            *slots &= !slot(*r);
          }
        }
      }
    }
    let Some(span) = to.range() else {
      return;
    };
    let writes = within(&mut pending, span.clone());
    if writes.is_empty() {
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
    for (pc, slots) in writes {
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

// Positional fields are evaluated in fixed registers above the table.
// A fallback such as f(x) or 0 still releases that register on the
// false path, even when the entire constructor becomes a return value.
fn list_writes(lift: &Lift<'_>, stmt: &Stmt, pending: &mut [(usize, Registers)]) {
  let (site, target, values) = match stmt {
    Stmt::Return {
      site: Some(site),
      values,
    } => (site.range().start, Some(site.base), values),
    Stmt::Set(to, values) if matches!(values.as_slice(), [Expr::Table { .. }]) => {
      let Some(span) = to.range() else { return };
      let target = match to.as_slice() {
        [Expr::Reg(slot)] => Some(*slot),
        [_] => to.temporary_base(values),
        _ => None,
      };
      (span.start, target, values)
    }
    _ => return,
  };
  let [Expr::Table {
    base,
    fields,
    batch_size,
    copied_to: None,
    ..
  }] = values.as_slice()
  else {
    return;
  };
  let owner = *base;
  if target != Some(owner) {
    return;
  }
  let items = fields
    .iter()
    .filter_map(|(key, value)| key.is_none().then_some(value));
  let open = matches!(fields.last(), Some((None, Expr::Spread(_))));
  let total = items.clone().count();
  // Only the first batch has a known allocation site. An open final
  // operation occupies one field here, regardless of its result count.
  if total <= usize::from(open) || total > *batch_size {
    return;
  }
  let fixed = total - usize::from(open);
  let count = if open {
    Arity::Open
  } else {
    Arity::Fixed(fixed)
  };
  let Some((start, last)) = list_frame(lift, site, owner, count) else {
    return;
  };
  if open
    && last
      .checked_sub(1)
      .and_then(|pc| lift.graph.at(pc))
      .and_then(|step| step.operation.open_result())
      != Some(owner + 1 + fixed)
  {
    return;
  }
  let writes = within(pending, start..last);
  let Some(&(first, _)) = writes.first() else {
    return;
  };
  let mut unseen = crate::registers::range(owner + 1, owner + 1 + fixed);
  for pc in (first..last).rev() {
    let Some(step) = lift.graph.at(pc) else {
      continue;
    };
    let filled = unseen & step.possible_writes();
    if filled == Registers::EMPTY {
      continue;
    }
    unseen &= !filled;
    for (_, slots) in within(writes, pc..pc + 1) {
      for r in (*slots & filled).iter() {
        let Some(mut item) = items.clone().nth(r - owner - 1) else {
          continue;
        };
        while let Expr::Binary("and" | "or", _, last, None) = item {
          item = last;
        }
        if same_literal(step.operation, item) {
          *slots &= !slot(r);
        }
      }
    }
    if unseen == Registers::EMPTY {
      break;
    }
  }
}

fn list_frame(
  lift: &Lift<'_>,
  anchor: usize,
  owner: usize,
  count: Arity,
) -> Option<(usize, usize)> {
  let allocation =
    |op: Operation| matches!(op, Operation::NewTable { target, .. } if target == owner);
  let flush = |op: Operation| matches!(op, Operation::List(batch) if batch.table == owner);
  let list = |op: Operation| {
    matches!(op, Operation::List(batch)
      if batch.table == owner && batch.offset == 0 && batch.values.count == count)
  };
  let first = lift.graph.at(anchor)?;
  if allocation(first.operation) {
    let mut pc = first.end;
    loop {
      let step = lift.graph.at(pc)?;
      if flush(step.operation) {
        return list(step.operation).then_some((anchor, pc));
      }
      if step.possible_writes().contains(owner) {
        return None;
      }
      pc = step.end;
    }
  }
  let last = anchor.checked_sub(1)?;
  if !list(lift.graph.at(last)?.operation) {
    return None;
  }
  for pc in (0..last).rev() {
    let Some(step) = lift.graph.at(pc) else {
      continue;
    };
    if flush(step.operation) {
      return None;
    }
    if step.possible_writes().contains(owner) {
      return allocation(step.operation).then_some((pc, last));
    }
  }
  None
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
  observed_calls: Registers,
) -> bool {
  let mut stores = StoredValues::default();
  for stmt in body {
    if stores.conflicts(stmt) {
      return true;
    }
    stores.record(lift, stmt);
    // A callee is allocated above every active local. A binding
    // captured later in that slot must start after the call. Leaving
    // either declaration outside its arm moves the call and the
    // temporary references that a following lookup can still see.
    if observed_calls != Registers::EMPTY && bound & lift.all_captures != Registers::EMPTY {
      let callee = match stmt {
        Stmt::Call { base, .. } => Some(*base),
        Stmt::Set(_, values) => match values.as_slice() {
          [Expr::Call(.., base) | Expr::Method(.., base)] => Some(*base),
          _ => None,
        },
        _ => None,
      };
      if callee.is_some_and(|base| {
        observed_calls.contains(base)
          && bound & lift.all_captures & !Registers::below(base) != Registers::EMPTY
      }) {
        return true;
      }
    }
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
    let check = |inner: &[Stmt]| displaced(lift, inner, bound, affected, observed_calls);
    let lost = match stmt {
      Stmt::For(first, _, inner, _) => displaced(
        lift,
        inner,
        Registers::below(*first + 1),
        affected,
        observed_calls,
      ),
      Stmt::Each(first, count, _, inner, _) => displaced(
        lift,
        inner,
        Registers::below(*first + count),
        affected,
        observed_calls,
      ),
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
