//! A caller can keep the low slots of a finished Lua activation on its
//! stack. A subsequent metamethod can inspect weak values in those slots.
use super::implicit_callback;
use crate::bytecode::{
  InstructionGraph, NormalizedPrototype, Operand, Operation, RegisterValue, Store,
};
use crate::registers::Registers;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

// Siblings can call one another through a local, upvalue or argument.
// Share the bound across the chunk, computing it only when an actual
// candidate would change a slot left behind on return.
pub(in crate::ir::prototype) struct Callers<'a> {
  root: &'a NormalizedPrototype<'a>,
  exposure: OnceCell<Exposure>,
}

struct Exposure {
  slots: Registers,
  exports: HashSet<usize>,
}

impl<'a> Callers<'a> {
  pub(in crate::ir::prototype) fn new(root: &'a NormalizedPrototype<'a>) -> Self {
    Self {
      root,
      exposure: OnceCell::new(),
    }
  }

  pub(super) fn visible(&self, id: usize) -> Registers {
    if id == self.root.id {
      return Registers::EMPTY;
    }
    let exposure = self.exposure.get_or_init(|| analyze(self.root));
    if exposure.exports.contains(&id) {
      Registers::EMPTY
    } else {
      exposure.slots
    }
  }
}

// Register zero of a regular callee starts above its function slot.
// A later implicit call runs above the entire caller frame. Include
// alternate paths and back edges that could revisit an earlier lookup.
fn overlap(f: &NormalizedPrototype<'_>, graph: &InstructionGraph<'_>) -> usize {
  let stack = usize::from(f.signature.stack);
  let mut width = 0;
  let mut seen = 0;
  for (pc, step) in graph.iter() {
    match step.operation {
      Operation::Call { callee, .. } => seen = seen.max(stack.saturating_sub(callee + 1)),
      Operation::IteratorStep { base, .. } => {
        seen = seen.max(stack.saturating_sub(base + f.compiler.loops.generic_index));
      }
      _ => {}
    }
    if implicit_callback(step.operation, true)
      || step
        .flow
        .successors
        .iter()
        .flatten()
        .any(|&(next, _)| next <= pc)
    {
      width = width.max(seen);
    }
  }
  width
}

// Only an immediate global definition can qualify as an export.
// Ordinary tables can be traversed without naming their fields.
// The closure must have no other use through its register or a capture.
fn global_definition(
  graph: &InstructionGraph<'_>,
  pc: usize,
  target: usize,
  live: &OnceCell<Vec<Registers>>,
  captured: Registers,
) -> Option<usize> {
  let store = graph.at(pc)?;
  let Operation::Store(Store::Global { name, source }) = store.operation else {
    return None;
  };
  if target != source || captured.contains(target) {
    return None;
  }
  let after = live.get_or_init(|| graph.live_registers(|pc| Some(graph.at(pc)?.flow)));
  (!after.get(store.end)?.contains(target)).then_some(name)
}

fn analyze(root: &NormalizedPrototype<'_>) -> Exposure {
  let mut pending = vec![root];
  let mut exports = HashMap::new();
  let mut reads = HashSet::new();
  let mut dynamic = false;
  let mut width = 0;
  while let Some(f) = pending.pop() {
    pending.extend(&f.children);
    let graph = InstructionGraph::for_code(&f.code);
    width = width.max(overlap(f, &graph));
    if dynamic {
      continue;
    }
    let live = OnceCell::new();
    let captured = graph.captures_in(0..f.code.len());
    let global = |k| crate::ir::global_name(f, k);
    for (_, step) in graph.iter() {
      let key = match step.operation {
        Operation::Closure {
          prototype, target, ..
        } => {
          if let Some(child) = f.children.get(prototype) {
            let name =
              global_definition(&graph, step.end, target, &live, captured).and_then(global);
            // Multiple sites can give the same prototype different aliases.
            exports
              .entry(child.id)
              .and_modify(|n| *n = None)
              .or_insert(name);
          }
          continue;
        }
        // A reference to the environment itself can be passed to a
        // helper or traversed without a GETTABLE at the use site.
        Operation::Load {
          value: RegisterValue::Upvalue(i),
          ..
        } if Some(i) == f.environment => {
          dynamic = true;
          break;
        }
        Operation::Load {
          value: RegisterValue::Global(k),
          ..
        } if matches!(global(k), Some("_G" | "getfenv")) => {
          dynamic = true;
          break;
        }
        Operation::Load {
          value: RegisterValue::Global(k) | RegisterValue::Constant(k),
          ..
        } => k,
        Operation::Load {
          value: RegisterValue::Field { key, .. } | RegisterValue::UpvalueField { key, .. },
          ..
        }
        | Operation::Method { key, .. } => match key {
          Operand::Constant(k) => k,
          Operand::Register(_) => {
            dynamic = true;
            break;
          }
        },
        _ => continue,
      };
      if let Some(name) = global(key) {
        reads.insert(name);
      }
    }
  }
  Exposure {
    slots: Registers::below(width),
    exports: exports
      .into_iter()
      .filter_map(|(id, key)| (!dynamic && !reads.contains(key?)).then_some(id))
      .collect(),
  }
}
