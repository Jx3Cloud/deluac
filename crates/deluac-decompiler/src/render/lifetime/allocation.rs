//! Identify the first temporary used by a statement at a potential scope exit.

use crate::dialect::ClosureTarget;
use crate::ir::{Expr, Node, Stmt};
use crate::registers::{slot, Registers};
use crate::render::{arithmetic_opcode, register_or_constant};
use crate::simplify::{
  branch_local_frame, direct_guard_frame, loop_local_limit, operand_frame_base,
};

// Recover the first allocation made while computing a receiver such as
// (some_table or {}).field. Both paths must use the temporary before
// the outer field load can take place.
fn field_receiver_frame(value: &Expr) -> Option<usize> {
  let Expr::Field(table, _) = value else {
    return None;
  };
  match table.as_ref() {
    Expr::Field(..) => field_receiver_frame(table),
    Expr::Call(.., base) | Expr::Method(.., base) | Expr::Table { base, .. } => Some(*base),
    Expr::Binary("or" | "and", _, fallback, _) => match fallback.as_ref() {
      Expr::Table { base, .. } | Expr::Call(.., base) | Expr::Method(.., base) => Some(*base),
      _ => None,
    },
    _ => None,
  }
}

// A call keeps its original base when folded into a chain of arithmetic.
fn arithmetic_frame(mut value: &Expr) -> Option<usize> {
  while let Expr::Binary(op, left, ..) = value {
    arithmetic_opcode(op)?;
    value = left;
  }
  match value {
    Expr::Call(.., base) | Expr::Method(.., base) => Some(*base),
    _ => None,
  }
}

fn direct_frame(stmt: &Stmt, n: &Node, available: Registers) -> Option<usize> {
  if let Stmt::Locals(bindings, body, _) = stmt {
    // A discarded condition can be the only statement before the
    // selected return. Neither arm binds a local, so the return still
    // identifies the first free slot at the start of this block.
    if let [Stmt::If(test, yes, no), ret @ Stmt::Return { .. }] = body.as_slice() {
      if *bindings == Registers::EMPTY && yes.is_empty() && no.is_empty() {
        return operand_frame_base(ret)
          .filter(|&base| test.reads() & !Registers::below(base) == Registers::EMPTY);
      }
    }
    // A new lexical block can reuse a slot before evaluating any
    // calls. The first declaration gives its exact allocation base.
    if body.first()?.local_initializer() == Some(*bindings) {
      return bindings.iter().next();
    }
    let Stmt::Set(_, values) = body.first()? else {
      return None;
    };
    let [value] = values.as_slice() else {
      return None;
    };
    return field_receiver_frame(value).filter(|&slot| bindings.contains(slot));
  }
  let Stmt::Set(to, from) = stmt else {
    return operand_frame_base(stmt).or_else(|| loop_local_limit(stmt));
  };
  if let Some(base) = to.temporary_base(from) {
    return Some(base);
  }
  match to.as_slice() {
    // A merged LOADNIL can span a retiring slot and a new one.
    [Expr::Reg(first), ..]
      if available.contains(*first)
        && matches!(from.as_slice(), [Expr::Nil])
        && stmt
          .local_initializer()
          .is_some_and(|slots| slots & !available != Registers::EMPTY) =>
    {
      return Some(*first)
    }
    [_, _, ..] => return stmt.call_initializer()?.iter().next(),
    [Expr::Reg(_) | Expr::Up(_) | Expr::Global(_)] => {}
    [Expr::Field(table, key)]
      if register_or_constant(table).is_some() && register_or_constant(key).is_some() => {}
    _ => return None,
  }
  match from.as_slice() {
    // Lua 5.2 and 5.3 fix CLOSURE at the next free register. In 5.1 it can
    // write directly to an existing local, but storing the function
    // in a table or upvalue still requires a temporary.
    [Expr::Closure { base, .. }]
      if n.f.compiler.closure_target == ClosureTarget::FreshSlot
        || !matches!(to.as_slice(), [Expr::Reg(_)]) =>
    {
      Some(*base)
    }
    [Expr::Binary("..", _, _, Some(base))] => Some(*base),
    [value @ Expr::Binary(..)] => arithmetic_frame(value),
    // A computed lookup may have released the receiver register
    // before normalization redirected its key and destination.
    [Expr::Field(table, key)]
      if n.f.compiler.computed_upvalue_keys
        && matches!(table.as_ref(), Expr::TableUpvalue(_))
        && matches!(key.as_ref(), Expr::Reg(_) | Expr::RetainedLocal(_)) =>
    {
      n.f
        .code
        .get(to.range()?.end.checked_sub(1)?)?
        .upvalue_receiver()
    }
    [value @ Expr::Field(..)] => field_receiver_frame(value),
    _ => operand_frame_base(stmt),
  }
}

fn arithmetic_call_initializer(stmt: &Stmt, slot: usize) -> bool {
  let Stmt::Set(to, from) = stmt else {
    return false;
  };
  matches!((to.as_slice(), from.as_slice()),
    ([Expr::Reg(dst)], [value @ Expr::Binary(..)])
      if *dst == slot && arithmetic_frame(value) == Some(slot))
}

// Both slots are already occupied. The next declaration reuses the
// upper slot, so the preceding initializer can start a new scope below it.
fn adjacent_rebinding(stmt: &Stmt, next: &Stmt, available: Registers) -> Option<usize> {
  let Stmt::Set(to, from) = stmt else {
    return None;
  };
  let ([Expr::Reg(dst)], [value]) = (to.as_slice(), from.as_slice()) else {
    return None;
  };
  if !available.contains(*dst) || !available.contains(*dst + 1) {
    return None;
  }
  match value {
    Expr::Field(table, key)
      if matches!(table.as_ref(), Expr::Reg(_) | Expr::RetainedLocal(_))
        && matches!(key.as_ref(), Expr::K(_))
        && arithmetic_call_initializer(next, *dst + 1) =>
    {
      Some(*dst)
    }
    // A forward declaration can reuse the lower of two old locals.
    // Lua allocates the closure above it before copying it down.
    Expr::Nil
      if matches!(next, Stmt::Set(to, from)
      if matches!((to.as_slice(), from.as_slice()),
        ([Expr::Reg(slot)], [Expr::Closure{base, ..}]) if slot == dst && *base == *dst + 1)) =>
    {
      Some(*dst)
    }
    // NEWTABLE fixes the next free slot. A preceding literal can
    // start the new frame just below it, even after several calls
    // have filled adjacent groups of locals.
    Expr::Nil | Expr::K(_) | Expr::Bool(_) if next.table_destination() == Some(*dst + 1) => {
      Some(*dst)
    }
    Expr::Closure { base, .. }
      if base == dst
        && matches!(next, Stmt::Set(_, values) if matches!(values.as_slice(), [Expr::Nil]))
        && next.local_initializer()?.iter().next() == Some(*dst + 1) =>
    {
      Some(*dst)
    }
    _ => None,
  }
}

// The break arm and the following call assign the same outer locals.
// The call's frame starts above them. Slots used to stage the parallel
// assignment on the break path must be available before the branch.
fn result_frame_after_break(stmt: &Stmt, next: &Stmt) -> Option<usize> {
  let (Stmt::If(_, yes, no), Stmt::Set(to, values)) = (stmt, next) else {
    return None;
  };
  let ([Stmt::Set(other, _), Stmt::Break], [], [value]) =
    (yes.as_slice(), no.as_slice(), values.as_slice())
  else {
    return None;
  };
  let call = if let Expr::Spread(call) = value {
    call.as_ref()
  } else {
    value
  };
  let (Expr::Call(.., base) | Expr::Method(.., base)) = call else {
    return None;
  };
  let same_local = |(a, b)| match (register_or_constant(a), register_or_constant(b)) {
    (Some(r), Some(s)) => r == s && r < *base,
    _ => false,
  };
  (to.len() > 1
    && to.len() == other.len()
    && to.iter().zip(other.iter()).all(same_local)
    && stmt.free_registers() & !Registers::below(*base) == Registers::EMPTY)
    .then_some(*base)
}

// A search can try alternative allocations. Direct reconstruction
// requires a frame tied to this statement.
#[derive(Default)]
pub(super) struct Allocation {
  pub candidates: Registers,
  pub confirmed: Option<usize>,
}

impl Allocation {
  pub fn at(
    stmt: &Stmt,
    next: Option<&Stmt>,
    n: &Node,
    available: Registers,
    search: bool,
  ) -> Self {
    if available == Registers::EMPTY {
      return Self::default();
    }
    let mut evidence = Self::analyze(stmt, next, n, available);
    evidence.candidates &= available;
    if !search {
      evidence.candidates &= evidence.confirmed.map_or(Registers::EMPTY, slot);
    }
    evidence
  }

  fn analyze(stmt: &Stmt, next: Option<&Stmt>, n: &Node, available: Registers) -> Self {
    if let Some(base) = direct_frame(stmt, n, available)
      .or_else(|| adjacent_rebinding(stmt, next?, available))
      .or_else(|| {
        next
          .and_then(|next| result_frame_after_break(stmt, next))
          .filter(|&r| available.contains(r))
      })
    {
      return Allocation {
        candidates: slot(base),
        confirmed: Some(base),
      };
    }
    match stmt {
      Stmt::If(test, yes, no) => {
        // Testing direct operands or skipping an arm with an unconditional jump
        // needs no temporary. The first allocation in the arms can show
        // that a slot was already free on entry.
        if let Some(base) = direct_guard_frame(test, yes, no).or_else(|| {
          // An existing local can be assigned a literal before a call.
          // Its slot can start a new local here only if the call also
          // reuses a higher binding and no closure shares the old slot.
          branch_local_frame(test, yes, no)
            .filter(|&base| available.contains(base + 1) && !n.captured.contains(base))
        }) {
          return Allocation {
            candidates: slot(base),
            confirmed: Some(base),
          };
        }
        // An arm cannot confirm a temporary if the test's own terms
        // disagreed about its base. The solver can still try candidates.
        Allocation {
          candidates: test.prepared_inputs() & !test.reads(),
          confirmed: None,
        }
      }
      _ => Allocation::default(),
    }
  }
}
