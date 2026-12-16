//! Recover declarations whose effects survive register allocation.
//! The placement of a close marker, a checked global or a captured constant
//! determines the lifetime of the declaration, even in stripped bytecode.
use super::super::{regs, Capture, Expr, LocalAttribute, Stmt};
use super::{Lift, RegionState};
use crate::bytecode::Op;
use crate::registers::Registers;

pub(super) fn mark_close(lift: &Lift<'_>, state: &mut RegionState, slot: usize) -> Option<()> {
  // TBC marks an initialized slot and keeps that binding alive
  // even when the function never reads its value again.
  // Some initializers to the right of the closing variable can
  // still throw. Evaluate the entire declaration before installing it.
  if !matches!(state.body.last(),Some(Stmt::Set(targets,_)) if targets.contains(&Expr::Reg(slot))) {
    let (start, statement) = closing_declaration(lift, &state.body, slot)?;
    state.body.truncate(start);
    state.body.push(statement);
    state.origins.replace_suffix(state.body.len(), false);
    state.offsets.retain(|_, &mut index| index <= start);
  }
  let Stmt::Set(targets, _) = state.body.last_mut()? else {
    return None;
  };
  if !targets.contains(&Expr::Reg(slot)) {
    return None;
  }
  targets.attributes.push((slot, LocalAttribute::Close));
  Some(())
}

// Reassemble the right-hand side of a declaration when TBC marks
// a binding before the final result slot.
fn closing_declaration(lift: &Lift<'_>, body: &[Stmt], slot: usize) -> Option<(usize, Stmt)> {
  let Stmt::Set(targets, _) = body.last()? else {
    return None;
  };
  let &Expr::Reg(last) = targets.last()? else {
    return None;
  };
  if last <= slot {
    return None;
  }
  let mut start = body.len();
  for stmt in body.iter().rev() {
    let Stmt::Set(targets, _) = stmt else { break };
    if !targets.iter().all(|x| matches!(x,Expr::Reg(r) if *r>=slot)) {
      break;
    }
    start -= 1;
  }
  let locals = regs(slot, last + 1 - slot);
  let mut setup: Vec<_> = body[start..]
    .iter()
    .map(|stmt| match stmt {
      Stmt::Set(to, from) => Stmt::Set(to.clone(), from.clone()),
      _ => unreachable!(),
    })
    .collect();
  setup.push(Stmt::synthetic_return(locals.clone()));
  crate::simplify::block(
    &mut setup,
    lift.f,
    Registers::EMPTY,
    Registers::below(slot),
    lift.optimization,
    Default::default(),
  );
  let [Stmt::Return { values, .. }] = setup.as_mut_slice() else {
    return None;
  };
  if values
    .iter()
    .any(|x| x.reads() & !Registers::below(slot) != Registers::EMPTY)
  {
    return None;
  }
  Some((start, Stmt::assign(locals, std::mem::take(values))))
}

pub(super) fn mark_constants(body: &mut [Stmt], captures: &[Capture], kinds: &[u8]) {
  // Lua keeps a <const> marker only in the capture descriptor.
  // Attach it to this lifetime, not every use of the physical slot.
  for (binding, kind) in captures.iter().zip(kinds) {
    if let (Capture::Local(slot), 1) = (binding, *kind) {
      if let Some(targets) = body.iter_mut().rev().find_map(|stmt| match stmt {
        Stmt::Set(targets, _) if targets.contains(&Expr::Reg(*slot)) => Some(targets),
        _ => None,
      }) {
        if !targets.attributes.iter().any(|&(s, _)| s == *slot) {
          targets.attributes.push((*slot, LocalAttribute::Const));
        }
      }
    }
  }
}

// A checked declaration reads its destination a second time before
// storing. Match the read, the check and the write as a single unit.
struct CheckedStore {
  environment: Capture,
  name: usize,
  value: usize,
  // A name outside the immediate key range requires an address
  // prepared before the RHS. The check uses fresh scratch slots.
  address: Option<usize>,
  next: usize,
}

fn checked_store(lift: &Lift<'_>, pc: usize) -> Option<CheckedStore> {
  use crate::bytecode::{
    Operand::{Constant as Key, Register},
    Operation,
    RegisterValue::*,
    Store,
  };
  use Capture::{Local, Up};
  let op = |pc| Some(lift.graph.lift(pc).ok()?.operation);
  let load = |pc| match op(pc)? {
    Operation::Load { destination, value } => Some((destination, value)),
    _ => None,
  };
  let (scratch, read) = load(pc)?;
  let (environment, name, check) = match read {
    Global(name) => (Up(lift.f.environment?), name, pc + 1),
    UpvalueField {
      index,
      key: Key(name),
    } => (Up(index), name, pc + 1),
    Field {
      table,
      key: Key(name),
    } => (Local(table), name, pc + 1),
    Constant(name) => {
      let (
        dst,
        Field {
          table,
          key: Register(key),
        },
      ) = load(pc + 1)?
      else {
        return None;
      };
      if dst != scratch || key != scratch {
        return None;
      }
      (Local(table), name, pc + 2)
    }
    Upvalue(up) => {
      let (key, Constant(name)) = load(pc + 1)? else {
        return None;
      };
      let (
        dst,
        Field {
          table,
          key: Register(index),
        },
      ) = load(pc + 2)?
      else {
        return None;
      };
      if dst != scratch || table != scratch || key != scratch + 1 || index != key {
        return None;
      }
      (Up(up), name, pc + 3)
    }
    _ => return None,
  };
  let Operation::CheckGlobal(checked, key) = op(check)? else {
    return None;
  };
  if checked != scratch || key != name + 1 {
    return None;
  }
  crate::ir::global_name(lift.f, name)?;
  let Operation::Store(write) = op(check + 1)? else {
    return None;
  };
  let direct = check == pc + 1;
  let (value, address) = match (environment, write) {
    (
      Up(up),
      Store::Global {
        name: target,
        source,
      },
    ) if direct && Some(up) == lift.f.environment && target == name => (source, None),
    (
      Up(up),
      Store::UpvalueField {
        index,
        key: Key(k),
        value: Register(r),
      },
    ) if direct && index == up && k == name => (r, None),
    (
      Local(env),
      Store::Field {
        table,
        key: Key(k),
        value: Register(r),
      },
    ) if direct && table == env && k == name => (r, None),
    (
      Local(env),
      Store::Field {
        table,
        key: Register(slot),
        value: Register(r),
      },
    ) if !direct && table == env => (r, Some(slot)),
    (
      Up(_),
      Store::Field {
        table,
        key: Register(slot),
        value: Register(r),
      },
    ) if !direct && slot == table + 1 => (r, Some(table)),
    _ => return None,
  };
  (value + 1 == scratch).then_some(CheckedStore {
    environment,
    name,
    value,
    address,
    next: check + 2,
  })
}

// Prepared operands occupy a contiguous run immediately below the
// first result. Only consume them when every field agrees with the
// repeated read and no RHS instruction can observe or replace them.
fn prepared_addresses(
  body: &[Stmt],
  base: usize,
  address: &[(usize, Expr)],
) -> Option<(std::ops::Range<usize>, usize)> {
  let start = body
    .iter()
    .rposition(|stmt| matches!(stmt, Stmt::Set(dst, _) if dst.as_slice() == [Expr::Reg(base)]))?;
  let end = start + address.len();
  let mut pc = None;
  for (i, (stmt, (r, value))) in body.get(start..end)?.iter().zip(address).enumerate() {
    let Stmt::Set(dst, rhs) = stmt else {
      return None;
    };
    let span = dst.range()?;
    let first = *pc.get_or_insert(span.start);
    if *r != base + i
      || dst.as_slice() != [Expr::Reg(*r)]
      || rhs.as_slice() != std::slice::from_ref(value)
      || !dst.attributes.is_empty()
      || *span != (first + i..first + i + 1)
    {
      return None;
    }
  }
  let reserved = crate::registers::range(base, base + address.len());
  if body[end..]
    .iter()
    .any(|stmt| stmt.free_registers() & reserved != Registers::EMPTY)
  {
    return None;
  }
  Some((start..end, pc?))
}

// A 5.5 global declaration evaluates its entire RHS first. Each name
// is then read, checked for nil and assigned, from right to left.
pub(super) fn global_declaration(
  lift: &Lift<'_>,
  start: usize,
  end: usize,
  value: crate::bytecode::RegisterValue,
  state: &mut RegionState,
) -> Option<usize> {
  use crate::bytecode::{Operand, RegisterValue::*};
  let check = start
    + match value {
      Global(_)
      | UpvalueField {
        key: Operand::Constant(_),
        ..
      }
      | Field {
        key: Operand::Constant(_),
        ..
      } => 1,
      Constant(_) => 2,
      Upvalue(_) => 3,
      _ => return None,
    };
  if check + 1 >= end || lift.f.code.get(check)?.op != Op::CheckGlobal {
    return None;
  }
  let body = &mut state.body;
  let mut at = start;
  let mut stores = Vec::<CheckedStore>::new();
  while at + 3 <= end {
    let Some(store) = checked_store(lift, at) else {
      break;
    };
    if store.next > end
      || stores.last().is_some_and(|previous| {
        previous.value != store.value + 1 || previous.environment != store.environment
      })
    {
      break;
    }
    at = store.next;
    stores.push(store);
  }
  let first = stores.last()?.value;
  let env = stores.last()?.environment;
  let mut names = Vec::new();
  let mut values = Vec::new();
  let mut address = Vec::new();
  for store in stores.into_iter().rev() {
    if let Some(mut slot) = store.address {
      if let Capture::Up(up) = env {
        address.push((slot, Expr::Up(up)));
        slot += 1;
      }
      address.push((slot, Expr::K(store.name)));
    }
    let field = |table| Expr::Field(Box::new(table), Box::new(Expr::K(store.name)));
    names.push(match env {
      Capture::Local(r) => field(Expr::RetainedLocal(r)),
      Capture::Up(up) if Some(up) == lift.f.environment => Expr::Global(store.name),
      Capture::Up(up) => field(Expr::TableUpvalue(up)),
    });
    values.push(Expr::Reg(store.value));
  }
  let base = first.checked_sub(address.len())?;
  if matches!(env, Capture::Local(slot) if slot >= base) {
    return None;
  }
  let (setup, begin) = if address.is_empty() {
    (0..0, start)
  } else {
    prepared_addresses(body, base, &address)?
  };
  if lift.has_external_entry(begin, at) {
    return None;
  }
  if !setup.is_empty() {
    if lift.live_at(at) & crate::registers::range(base, first) != Registers::EMPTY {
      return None;
    }
    state.offsets.retain(|_, &mut i| i <= setup.start);
    body.drain(setup);
  }
  if let Some(Stmt::Set(targets, initializers)) = body.last_mut() {
    if targets.as_slice() == values && targets.attributes.is_empty() {
      values = std::mem::take(initializers);
      body.pop();
    }
  }
  let mut declaration = Stmt::assign(names, values);
  let Stmt::Set(targets, _) = &mut declaration else {
    unreachable!()
  };
  targets.declares_globals = true;
  body.push(declaration.at_operands(begin..at));
  Some(at)
}
