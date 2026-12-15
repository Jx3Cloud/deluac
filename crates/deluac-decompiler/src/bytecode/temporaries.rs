//! Collapse short-lived operand slots when the result has a distinct destination.
use super::relocate::patch_jump;
use super::{fields, jump_target, Exit, InstructionGraph, NormalizedCode, Op, Operation, Word};
use crate::registers::Registers;
use crate::{Error, Result};

// For upvalue[key()], the call leaves its result in the target register.
// Lua then reads the table into a higher register just before indexing it.
// A relocatable key can instead occupy the higher register, leaving a hole
// for the table. Recover the single lookup without changing the order in
// which expressions are evaluated. Never discard a live or captured slot.
pub(super) fn fold_temporary_slots(
  code: &mut NormalizedCode<'_>,
  starts: &mut [Option<usize>],
  incoming: usize,
) -> Result<()> {
  // GETTABUP can use a relocatable key without a separate receiver
  // load. It needs the second pass even if no instruction can be removed.
  let mut has_key = false;
  let candidates = code
    .windows(2)
    .enumerate()
    .filter_map(|(pc, pair)| {
      let (op, first, _, _, _) = fields(pair[0]);
      let (next, dst, table, key, _) = fields(pair[1]);
      match next {
        Op::Move if op == Op::Concat && table == first && dst < first => Some((pc, first)),
        Op::GetTable
          if op == Op::GetUpval && table == first && key < 256 && table.abs_diff(key) == 1 =>
        {
          Some((pc, table))
        }
        Op::GetTabUp if key == first && key == dst + 1 && key < 256 && op.starts_value() => {
          has_key = true;
          None
        }
        _ => None,
      }
    })
    .collect::<Vec<_>>();
  if !has_key && candidates.is_empty() {
    return Ok(());
  }
  let graph = InstructionGraph::for_code(code);
  let parameters = Registers::below(incoming);
  let open = graph.open_captures();
  let mut load = vec![false; code.len()];
  let mut entered = vec![false; code.len() + 1];
  for (pc, step) in graph.iter() {
    load[pc] = step.end == pc + 1
      && step.exit == Exit::Next
      && matches!(step.operation, Operation::Load { .. });
    for (target, _) in step.flow.successors.into_iter().flatten() {
      if target != step.end {
        if let Some(entry) = entered.get_mut(target) {
          *entry = true;
        }
      }
    }
  }
  let live = graph.live_registers(|pc| graph.at(pc).map(|s| s.flow));
  let mut remove = vec![false; code.len()];
  for (pc, scratch) in candidates {
    let (_, _, b, c, _) = fields(code[pc]);
    let (next, dst, _, key, _) = fields(code[pc + 1]);
    if entered[pc + 1]
      || !load[pc]
      || !load[pc + 1]
      || (parameters | open[pc]).contains(scratch)
      || live.get(pc + 2).is_none_or(|slots| slots.contains(scratch))
    {
      continue;
    }
    // CONCAT overwrites its first operand on Lua 5.4 and 5.5.
    // The copy out of that dead frame is its real destination.
    code.words[pc + 1] = if next == Op::Move {
      Word::abc(Op::Concat, dst, b, c)
    } else {
      Word::abc(Op::GetTabUp, dst, b, key)
        .with_origin(super::WordOrigin::UpvalueReceiver(scratch as u8))
    };
    remove[pc] = true;
  }

  // Work back from the outer lookup. A key can itself be a lookup
  // whose result now belongs in the same slot as its own key. Never
  // move a write across an incoming edge, or into an open capture.
  // Liveness describes the original words. After redirecting the
  // producer, its old destination is no longer read by this lookup.
  let mut redirected = None;
  for pc in (1..code.len()).rev() {
    let (Op::GetTabUp, dst, upvalue, key, _) = fields(code[pc]) else {
      continue;
    };
    if key >= 256 || entered[pc] || !load[pc] || remove[pc] {
      continue;
    }
    let (start, slot) = if remove[pc - 1] {
      (pc - 1, fields(code[pc - 1]).1)
    } else {
      (pc, dst)
    };
    if slot + 1 != key
      || dst > slot
      || start == 0
      || entered[start]
      || (parameters | open[start]).contains(key)
      || open[start].contains(slot)
      || redirected != Some((pc, key)) && live.get(pc + 1).is_none_or(|slots| slots.contains(key))
    {
      continue;
    }
    let producer = start - 1;
    let (op, result, b, c, _) = fields(code[producer]);
    if !load[producer] || result != key || remove[producer] {
      continue;
    }
    code.words[producer] = Word::abc(op, slot, b, c).with_origin(code[producer].origin);
    code.words[pc] = Word::abc(Op::GetTabUp, dst, upvalue, slot).with_origin(code[pc].origin);
    redirected = Some((producer, result));
  }
  if !remove.contains(&true) {
    return Ok(());
  }
  let mut offsets = Vec::with_capacity(code.len() + 1);
  let mut dest = 0;
  for &drop in &remove {
    offsets.push(dest);
    if !drop {
      dest += 1;
    }
  }
  offsets.push(dest);
  for (pc, &drop) in remove.iter().enumerate() {
    if drop {
      continue;
    }
    let at = offsets[pc];
    let word = code[pc];
    code.words[at] = word;
    if matches!(word.op, Op::Jmp | Op::ForLoop | Op::ForPrep) {
      let target = jump_target(code, pc)
        .and_then(|pc| offsets.get(pc))
        .ok_or(Error::InvalidJumpOffset { pc })?;
      patch_jump(&mut code.words, at, *target)?;
    }
  }
  code.words.truncate(dest);
  for pc in starts.iter_mut().flatten() {
    *pc = offsets[*pc];
  }
  Ok(())
}
