//! Collapse short-lived operand slots when the result has a distinct destination.
use super::normalize::patch_jump;
use super::{fields, jump_target, Exit, InstructionGraph, NormalizedCode, Op, Operation, Word};
use crate::registers::Registers;
use anyhow::{Context, Result};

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
          Some((pc, key))
        }
        _ => None,
      }
    })
    .collect::<Vec<_>>();
  if candidates.is_empty() {
    return Ok(());
  }
  let graph = InstructionGraph::for_code(code);
  let protected = Registers::below(incoming) | graph.captures_in(0..code.len());
  let mut entered = vec![false; code.len() + 1];
  for (_, step) in graph.iter() {
    for (target, _) in step.flow.successors.into_iter().flatten() {
      if target != step.end {
        if let Some(entry) = entered.get_mut(target) {
          *entry = true;
        }
      }
    }
  }
  let live = graph.live_registers(|pc| graph.at(pc).map(|s| s.flow));
  struct Rewrite {
    pc: usize,
    key_setup: Option<Word>,
    first: Option<Word>,
    second: Word,
  }
  let mut rewrites = Vec::new();
  for (pc, scratch) in candidates {
    if entered[pc + 1]
      || protected.contains(scratch)
      || live.get(pc + 2).is_none_or(|slots| slots.contains(scratch))
    {
      continue;
    }
    let Some(first) = graph.at(pc) else { continue };
    if first.end != pc + 1
      || first.exit != Exit::Next
      || !matches!(first.operation, Operation::Load { .. })
    {
      continue;
    }
    let (op, _, b, c, _) = fields(code[pc]);
    let (next, dst, table, key, _) = fields(code[pc + 1]);
    if next == Op::Move {
      // CONCAT overwrites its first operand in Lua 5.4 and later.
      // A copy out of the dead operand frame is the destination of
      // that same expression, even at the end of a logical choice.
      rewrites.push(Rewrite {
        pc,
        key_setup: None,
        first: None,
        second: Word::abc(Op::Concat, dst, b, c),
      });
    } else if next == Op::GetTable {
      // With a relocatable key the compiler can leave a slot for
      // GETUPVAL between the receiver and the key. The lookup reads
      // the key before writing dst, so its dead receiver slot can
      // take the result without introducing a second local.
      let compact = dst < table
        && key == table + 1
        && pc > 0
        && !entered[pc]
        && !protected.contains(key)
        && !live[pc + 2].contains(key)
        && graph.at(pc - 1).is_some_and(|step| step.end == pc)
        && matches!(fields(code[pc-1]), (Op::GetTable, into, from, ..) if into == key && from == table);
      let key_setup =
        compact.then(|| Word::abc(Op::GetTable, table, table, fields(code[pc - 1]).3));
      rewrites.push(Rewrite {
        pc,
        key_setup,
        first: None,
        second: Word::abc(Op::GetTabUp, dst, b, if compact { table } else { key }),
      });
    } else {
      rewrites.push(Rewrite {
        pc,
        key_setup: None,
        first: Some(Word::abc(op, dst, b, c)),
        second: Word::abc(Op::GetTabUp, dst, table, dst),
      });
    }
  }
  if rewrites.is_empty() {
    return Ok(());
  }
  let mut remove = vec![false; code.len()];
  let mut last = None;
  for Rewrite {
    pc,
    key_setup,
    first,
    second,
  } in rewrites
  {
    if last.is_some_and(|last| last + usize::from(key_setup.is_some()) >= pc) {
      continue;
    }
    if let Some(word) = key_setup {
      code.words[pc - 1] = word;
    }
    if let Some(word) = first {
      code.words[pc] = word;
    } else {
      remove[pc] = true;
    }
    code.words[pc + 1] = second;
    last = Some(pc + 1);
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
        .context("invalid jump")?;
      patch_jump(&mut code.words, at, *target)?;
    }
  }
  code.words.truncate(dest);
  for pc in starts.iter_mut().flatten() {
    *pc = offsets[*pc];
  }
  Ok(())
}
