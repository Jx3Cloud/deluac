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
    false,
    false,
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

// A 5.5 global declaration evaluates its entire RHS first. Each name
// is then read, checked for nil and assigned, from right to left.
// Preserve the checks even when a declaration has multiple results.
pub(super) fn global_declaration(
  lift: &Lift<'_>,
  start: usize,
  end: usize,
  body: &mut Vec<Stmt>,
) -> Option<usize> {
  let mut at = start;
  let mut names = Vec::new();
  let mut values = Vec::new();
  while at + 3 <= end {
    let Some((Op::GetGlobal, scratch, _, _, name)) = lift.ins(at) else {
      break;
    };
    let Some((Op::CheckGlobal, checked, key, ..)) = lift.ins(at + 1) else {
      break;
    };
    let Some((Op::SetGlobal, value, _, _, target)) = lift.ins(at + 2) else {
      break;
    };
    if scratch != checked
      || key != name + 1
      || name != target
      || scratch != value + 1
      || values.last().is_some_and(|r| *r != Expr::Reg(scratch))
    {
      break;
    }
    names.push(Expr::Global(name));
    values.push(Expr::Reg(value));
    at += 3;
  }
  if names.is_empty() || lift.has_external_entry(start, at) {
    return None;
  }
  names.reverse();
  values.reverse();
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
  body.push(declaration.at_operands(start..at));
  Some(at)
}
