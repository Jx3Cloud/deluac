//! Identify the first temporary used by a statement at a potential scope exit.

use crate::bytecode::fields;
use crate::ir::{Expr, Node, Stmt, UnaryOp};
use crate::registers::{slot, Registers};
use crate::render::{arithmetic_opcode, comparison_opcode, guard, register_or_constant};
use crate::simplify::{first_arm_frame, first_choice_operand, operand_frame_base};

// Return the code preceding this receiver so another operand can be
// matched immediately before it, regardless of the number of lookups.
fn before_receiver<'a>(value: &Expr, dst: usize, code: &'a [u32]) -> Option<&'a [u32]> {
  let (&word, prefix) = code.split_last()?;
  let Expr::Field(table, key) = value else {
    return (loaded_from(word, value) == Some(dst)).then_some(prefix);
  };
  let (op, target, receiver, field, _) = fields(word);
  if target != dst || register_or_constant(key) != Some(field) {
    return None;
  }
  match table.as_ref() {
    Expr::TableUpvalue(up) => {
      (op == crate::bytecode::lua52::GETTABUP && receiver == *up).then_some(prefix)
    }
    Expr::Reg(r) | Expr::RetainedLocal(r) => (op == 6 && receiver == *r).then_some(prefix),
    value if op == 6 => before_receiver(value, receiver, prefix),
    _ => None,
  }
}

fn loaded_receiver(value: &Expr, dst: usize, code: &[u32]) -> bool {
  before_receiver(value, dst, code).is_some()
}

// A new local can reuse the temporary that held the receiver. An
// assignment to an existing local will have to use a different slot.
// Do not infer a scope if both cases occur for this same expression.
fn field_initializer(value: &Expr, dst: usize, code: &[u32]) -> bool {
  let Expr::Field(table, key) = value else {
    return false;
  };
  if !matches!(
    table.as_ref(),
    Expr::Global(_) | Expr::Up(_) | Expr::Field(..)
  ) {
    return false;
  }
  let Some(key) = register_or_constant(key) else {
    return false;
  };
  let mut matched = false;
  for (pc, &instruction) in code.iter().enumerate() {
    let (6, target, receiver, field, _) = fields(instruction) else {
      continue;
    };
    if target == dst && field == key && loaded_receiver(table, receiver, &code[..pc]) {
      if receiver != dst {
        return false;
      }
      matched = true;
    }
  }
  matched
}

// A value loaded solely for a condition uses the next free register.
// Match its full receiver chain and the consuming test. Ignore repeated
// expressions that could refer to different registers.
fn tested_temporary(first: &Expr, code: &[u32]) -> Option<usize> {
  let (op, swapped, value, other) = if let Expr::Binary(operator, left, right, _) = first {
    let (op, swapped) = comparison_opcode(operator)?;
    (
      op,
      swapped,
      left.as_ref(),
      Some(register_or_constant(right)?),
    )
  } else {
    (26, false, first, None)
  };
  if !matches!(
    value,
    Expr::Field(..)
      | Expr::Global(_)
      | Expr::Up(_)
      | Expr::Unary(UnaryOp::Length, _)
      | Expr::Binary(..)
  ) {
    return None;
  }
  let mut matched = None;
  for (pc, &word) in code.iter().enumerate().skip(1) {
    let (opcode, a, b, c, _) = fields(word);
    if op != opcode || code.get(pc + 1).is_none_or(|word| word & 63 != 22) {
      continue;
    }
    let dst = match other {
      None => a,
      Some(operand) if swapped && operand == b => c,
      Some(operand) if !swapped && operand == c => b,
      _ => continue,
    };
    let (load, target, left, right, _) = fields(code[pc - 1]);
    if target != dst {
      continue;
    }
    let found = match value {
      Expr::Unary(UnaryOp::Length, item) => load == 20 && register_or_constant(item) == Some(left),
      Expr::Binary(op, x, y, _) => {
        arithmetic_opcode(op) == Some(load)
          && register_or_constant(x) == Some(left)
          && register_or_constant(y) == Some(right)
      }
      _ => loaded_receiver(value, dst, &code[..pc]),
    };
    if found {
      if matched.is_some_and(|earlier| earlier != dst) {
        return None;
      }
      matched = Some(dst);
    }
  }
  matched
}

// A comparison of two register/constant operands takes no temporary.
// The first allocation can be on the other side of a short-circuit test.
fn next_guard_temporary(test: &Expr, code: &[u32]) -> Option<usize> {
  let Expr::Binary("and" | "or", left, right, _) = test else {
    return None;
  };
  let Expr::Binary(operator, a, b, _) = left.as_ref() else {
    return None;
  };
  comparison_opcode(operator)?;
  register_or_constant(a)?;
  register_or_constant(b)?;
  tested_temporary(first_choice_operand(right), code)
    .filter(|&r| test.reads() & !Registers::below(r) == Registers::EMPTY)
}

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

// The leftmost operands of an arithmetic chain allocate first. A call
// records its own base. For two field loads require both receiver chains
// immediately before the operation that consumes the two temporaries.
fn arithmetic_frame(mut value: &Expr, field_target: Option<(usize, &[u32])>) -> Option<usize> {
  while let Expr::Binary(op, left, right, _) = value {
    let opcode = arithmetic_opcode(op)?;
    if let (Some((dst, code)), Expr::Field(..), Expr::Field(..)) =
      (field_target, left.as_ref(), right.as_ref())
    {
      let mut matched = false;
      for (pc, &word) in code.iter().enumerate() {
        let (instr, target, a, b, _) = fields(word);
        if instr != opcode || target != dst {
          continue;
        }
        if before_receiver(right, b, &code[..pc])
          .is_some_and(|prefix| loaded_receiver(left, a, prefix))
        {
          if a != dst || b != dst + 1 {
            return None;
          }
          matched = true;
        }
      }
      return matched.then_some(dst);
    }
    value = left;
  }
  match value {
    Expr::Call(.., base) | Expr::Method(.., base) => Some(*base),
    _ => None,
  }
}

fn direct_frame(stmt: &Stmt, n: &Node, available: Registers) -> Option<usize> {
  if let Stmt::Locals(bindings, body, _) = stmt {
    let Stmt::Set(_, values) = body.first()? else {
      return None;
    };
    let [value] = values.as_slice() else {
      return None;
    };
    return field_receiver_frame(value).filter(|&slot| bindings.contains(slot));
  }
  let Stmt::Set(to, from) = stmt else {
    return operand_frame_base(stmt);
  };
  // Computing a field target can itself allocate temporaries below
  // the right hand side. Only a bound receiver and RK key are free.
  match to.as_slice() {
    [Expr::Reg(dst)]
      if available.contains(*dst)
        && matches!(from.as_slice(), [value] if field_initializer(value, *dst, &n.f.code)) =>
    {
      return Some(*dst)
    }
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
    // Lua 5.2 fixes CLOSURE at the next free register. In 5.1 it can
    // write directly to an existing local, but storing the function
    // in a table or upvalue still requires a temporary.
    [Expr::Closure { base, .. }]
      if n.f.version() == crate::func::LuaVersion::Lua52
        || !matches!(to.as_slice(), [Expr::Reg(_)]) =>
    {
      Some(*base)
    }
    [Expr::Binary("..", _, _, Some(base))] => Some(*base),
    [value @ Expr::Binary(..)] => {
      let dst = match to.as_slice() {
        [Expr::Reg(slot)] if available.contains(*slot) => Some((*slot, n.f.code.as_slice())),
        _ => None,
      };
      arithmetic_frame(value, dst)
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
      if *dst == slot && arithmetic_frame(value, None) == Some(slot))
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
    Expr::Nil if next.table_destination() == Some(*dst + 1) => Some(*dst),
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

fn prepared_test(test: &Expr, n: &Node) -> Registers {
  guard::Operand::from_test(first_choice_operand(test), false, n)
    .map_or(Registers::EMPTY, |operand| {
      operand.prepared_slots(&n.f.code)
    })
}

fn loaded_from(word: u32, value: &Expr) -> Option<usize> {
  match (fields(word), value) {
    ((4, dst, b, ..), Expr::Up(up)) if b == *up => Some(dst),
    ((5, dst, _, _, k), Expr::Global(global)) if k == *global => Some(dst),
    _ => None,
  }
}

fn store_allocations(target: &Expr, value: &Expr, code: &[u32]) -> Registers {
  let Expr::Field(receiver, key) = target else {
    return Registers::EMPTY;
  };
  let Some(key) = register_or_constant(key) else {
    return Registers::EMPTY;
  };
  if let Some(rhs) = register_or_constant(value) {
    if !matches!(
      receiver.as_ref(),
      Expr::Global(_) | Expr::Up(_) | Expr::Field(..)
    ) {
      return Registers::EMPTY;
    }
    return code
      .iter()
      .enumerate()
      .filter_map(|(pc, &instruction)| {
        let (9, dst, b, c, _) = fields(instruction) else {
          return None;
        };
        (b == key && c == rhs && loaded_receiver(receiver, dst, &code[..pc])).then_some(dst)
      })
      .fold(Registers::EMPTY, |found, dst| found | slot(dst));
  }
  match (receiver.as_ref(), value) {
    (Expr::Reg(receiver), Expr::Up(_) | Expr::Global(_)) => code
      .windows(2)
      .filter_map(|pair| {
        let dst = loaded_from(pair[0], value)?;
        matches!(fields(pair[1]), (9, a, b, c, _) if a == *receiver && b == key && c == dst)
          .then_some(dst)
      })
      .fold(Registers::EMPTY, |found, dst| found | slot(dst)),
    // The compiler loads a field store's receiver before its closure, and
    // capture descriptors appear between CLOSURE and SETTABLE.
    (
      Expr::Field(..) | Expr::Up(_) | Expr::Global(_),
      Expr::Closure {
        prototype,
        captures,
        ..
      },
    ) => code
      .windows(captures.len() + 2)
      .enumerate()
      .filter_map(|(pc,words)| {
        let (36, base, _, _, child)=fields(words[0]) else {return None;};
        let dst = base.checked_sub(1)?;
        (child == *prototype
          && matches!(fields(words[words.len() - 1]), (9, a, b, c, _) if a == dst && b == key && c == base)
          && loaded_receiver(receiver,dst,&code[..pc]))
          .then_some(dst)
      })
      .fold(Registers::EMPTY, |found, dst| found | slot(dst)),
    _ => Registers::EMPTY,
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
    && to.iter().zip(other).all(same_local)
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
    let mut evidence = Self::analyze(stmt, next, n, available, search);
    evidence.candidates &= available;
    if !search {
      evidence.candidates &= evidence.confirmed.map_or(Registers::EMPTY, slot);
    }
    evidence
  }

  fn analyze(
    stmt: &Stmt,
    next: Option<&Stmt>,
    n: &Node,
    available: Registers,
    search: bool,
  ) -> Self {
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
        let mut first = first_choice_operand(test);
        if let Expr::Unary(UnaryOp::Not, inner) = first {
          first = inner;
        }
        // A call can supply either the guard itself or the first
        // operand of a comparison. Otherwise require the same frame
        // at the start of each allocating arm.
        let operand = match first {
          Expr::Binary("==" | "~=" | "<" | "<=" | ">" | ">=", left, _, _) => left.as_ref(),
          _ => first,
        };
        if let Some(base) = tested_temporary(first, &n.f.code)
          .or_else(|| next_guard_temporary(test, &n.f.code))
          .filter(|&r| first.reads() & !Registers::below(r) == Registers::EMPTY)
        {
          return Allocation {
            candidates: slot(base),
            confirmed: Some(base),
          };
        }
        let confirmed = match operand {
          Expr::Call(.., base) | Expr::Method(.., base) => Some(*base),
          _ => first_arm_frame(yes, no),
        };
        if !search && !confirmed.is_some_and(|r| available.contains(r)) {
          return Self::default();
        }
        // Testing a local uses no temporary of its own. The first
        // allocation inside the branch can reuse a slot before the test.
        if matches!(first, Expr::Reg(_) | Expr::RetainedLocal(_)) {
          if let Some(base) =
            confirmed.filter(|&base| test.reads() & !Registers::below(base) == Registers::EMPTY)
          {
            return Allocation {
              candidates: slot(base),
              confirmed: Some(base),
            };
          }
        }
        let candidates = prepared_test(test, n);
        Allocation {
          candidates,
          confirmed: confirmed.filter(|_| candidates.count() == 1),
        }
      }
      Stmt::Set(to, from) => match (to.as_slice(), from.as_slice()) {
        (
          [target @ (Expr::Reg(_) | Expr::Up(_) | Expr::Global(_))],
          [test @ Expr::Binary("and" | "or", left, ..)],
        ) => {
          let confirmed = match target {
            // Updating a name from its own previous value tests that
            // name in the first temporary before storing the result.
            Expr::Up(_) | Expr::Global(_) if target == first_choice_operand(test) => {
              tested_temporary(target, &n.f.code)
            }
            Expr::Reg(dst) if matches!(left.as_ref(), Expr::Up(_) | Expr::Global(_)) => Some(*dst),
            _ => None,
          };
          Allocation {
            candidates: prepared_test(test, n),
            confirmed,
          }
        }
        ([target], [value]) => {
          // A store can load the table immediately below its closure.
          let candidates = store_allocations(target, value, &n.f.code);
          let confirmed = match value {
            Expr::Closure { base, .. } => base.checked_sub(1),
            _ if register_or_constant(value).is_some() && candidates.count() == 1 => {
              candidates.iter().next()
            }
            _ => None,
          };
          Allocation {
            candidates,
            confirmed,
          }
        }
        _ => Allocation::default(),
      },
      _ => Allocation::default(),
    }
  }
}
