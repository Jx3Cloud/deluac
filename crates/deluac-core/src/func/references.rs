//! Compare executable references without changing registers or control flow.

use super::{Chunk, Constant, Function, UpvalueBinding};
use crate::bytecode::{
  fields, wire_instructions, Argument, BlockInstruction, Capture, ClosureBindings, Exit,
  InstructionGraph, NormalizedCode, Operation, Word,
};

impl Chunk {
  /// Check whether every instruction has the same operands after resolving
  /// constants by value and upvalues by their enclosing closure bindings.
  /// Register slots, control flow, prototype order, and numeric representation
  /// must agree. Debug information and unreferenced constants are outside this
  /// comparison.
  pub fn matches_after_resolving_references(&self, other: &Self) -> bool {
    self.version() == other.version()
      && self.main.bindings == other.main.bindings
      && self.main.upvalue_kinds == other.main.upvalue_kinds
      && self.layout.same_number_model(other.layout)
      && match_prototype(&self.main, &other.main, &identity_bindings(&self.main)).is_some()
  }
}

fn identity_bindings(function: &Function) -> Vec<usize> {
  (0..usize::from(function.signature[0])).collect()
}

fn match_prototype(left: &Function, right: &Function, upvalues: &[usize]) -> Option<()> {
  let len = left.code.len();
  if left.version() != right.version()
    || left.signature != right.signature
    || len == 0
    || len != right.code.len()
    || left.children.len() != right.children.len()
  {
    return None;
  }

  let right_upvalues = identity_bindings(right);
  let references = References {
    left: &left.constants,
    right: &right.constants,
    upvalues,
  };
  let mut child_maps = vec![None; left.children.len()];
  if left.version().has_bindings() {
    // Compare the original word positions, before expanding jumps and closures.
    let a = wire_instructions(left).ok()?;
    let b = wire_instructions(right).ok()?;
    for (a, b) in a.iter().zip(&b) {
      if a.opcode != b.opcode || !references.matches_arguments(a.arguments, b.arguments) {
        return None;
      }
    }
    for ((a, b), mapping) in left
      .children
      .iter()
      .zip(&right.children)
      .zip(&mut child_maps)
    {
      let captures = |child: &Function, slots: &[usize]| -> Option<Vec<(Capture, u8)>> {
        child
          .bindings
          .as_ref()?
          .iter()
          .enumerate()
          .map(|(index, binding)| {
            let capture = match *binding {
              UpvalueBinding::Stack(r) if r < left.signature[3] => Capture::Local(r.into()),
              UpvalueBinding::Outer(i) => Capture::Up(*slots.get(usize::from(i))?),
              _ => return None,
            };
            Some((
              capture,
              child.upvalue_kinds.get(index).copied().unwrap_or(0),
            ))
          })
          .collect()
      };
      match_bindings(
        mapping,
        captures(a, upvalues)?,
        captures(b, &right_upvalues)?,
      )?;
    }
  } else {
    match_lua51_code(left, right, &references, &right_upvalues, &mut child_maps)?;
  }
  for ((a, b), mapping) in left.children.iter().zip(&right.children).zip(child_maps) {
    let upvalues = mapping.unwrap_or_else(|| identity_bindings(a));
    match_prototype(a, b, &upvalues)?;
  }
  Some(())
}

fn match_lua51_code(
  left: &Function,
  right: &Function,
  references: &References<'_>,
  right_upvalues: &[usize],
  child_maps: &mut [Option<Vec<usize>>],
) -> Option<()> {
  let len = left.code.len();
  let left_code = NormalizedCode::lua51(left).ok()?;
  let right_code = NormalizedCode::lua51(right).ok()?;
  let left_graph = InstructionGraph::for_code(&left_code);
  let right_graph = InstructionGraph::for_code(&right_code);
  for (a, b) in left_graph
    .lift_block(0..len)
    .zip(right_graph.lift_block(0..len))
  {
    let (a, b) = (a.ok()?, b.ok()?);
    if a.pc != b.pc || a.end != b.end || a.exit != b.exit || !valid_targets(a, &left_graph) {
      return None;
    }
    if !references.matches_word(left_code[a.pc], right_code[b.pc]) {
      return None;
    }
    let left_payload = &left_code[a.pc + 1..a.end];
    let right_payload = &right_code[b.pc + 1..b.end];
    if let (
      Operation::Closure {
        prototype,
        bindings: a,
        ..
      },
      Operation::Closure { bindings: b, .. },
    ) = (a.operation, b.operation)
    {
      let stack = usize::from(left.signature[3]);
      let from = capture_keys(a, left_payload, references.upvalues, stack)?;
      let to = capture_keys(b, right_payload, right_upvalues, stack)?;
      match_bindings(&mut child_maps[prototype], from, to)?;
    } else if left_payload != right_payload {
      return None;
    }
  }
  Some(())
}

fn valid_targets(instruction: BlockInstruction<'_>, graph: &InstructionGraph<'_>) -> bool {
  let is_start = |target| graph.at(target).is_some();
  match instruction.exit {
    Exit::Next => is_start(instruction.end),
    Exit::Jump(target) | Exit::TailCall { resume: target } => is_start(target),
    Exit::Branch { taken, skipped } => {
      let uses_jump_word = matches!(
        instruction.operation,
        Operation::Test(_) | Operation::TestSet(_) | Operation::IteratorStep { .. }
      );
      is_start(skipped)
        && graph
          .lift(taken)
          .is_ok_and(|target| !uses_jump_word || matches!(target.operation, Operation::Jump))
    }
    Exit::Return => true,
  }
}

// Capture payloads encode MOVE or GETUPVAL. Match the cell and preserve the
// other fields, even when the payload's position within the closure changes.
fn capture_keys(
  bindings: ClosureBindings<'_>,
  payload: &[Word],
  upvalues: &[usize],
  stack: usize,
) -> Option<Vec<(Capture, usize, usize)>> {
  bindings
    .iter()
    .zip(payload)
    .map(|(binding, word)| {
      let capture = match binding.ok()? {
        Capture::Local(register) if register < stack => Capture::Local(register),
        Capture::Up(index) => Capture::Up(*upvalues.get(index)?),
        _ => return None,
      };
      let (_, a, _, c, _) = fields(*word);
      Some((capture, a, c))
    })
    .collect()
}

fn match_bindings<T: Eq>(mapping: &mut Option<Vec<usize>>, from: Vec<T>, to: Vec<T>) -> Option<()> {
  if from.len() != to.len() {
    return None;
  }
  if let Some(map) = mapping {
    // A prototype may be instantiated more than once. The same slot
    // permutation must account for each of those closure instructions.
    return (map.len() == from.len()
      && from
        .iter()
        .zip(map)
        .all(|(binding, target)| to.get(*target) == Some(binding)))
    .then_some(());
  }
  let mut available: Vec<_> = to.into_iter().map(Some).collect();
  *mapping = Some(
    from
      .into_iter()
      .map(|binding| {
        let target = available
          .iter()
          .position(|slot| slot.as_ref() == Some(&binding))?;
        available[target] = None;
        Some(target)
      })
      .collect::<Option<_>>()?,
  );
  Some(())
}

struct References<'a> {
  left: &'a [Constant],
  right: &'a [Constant],
  upvalues: &'a [usize],
}

impl References<'_> {
  fn matches_word(&self, left: Word, right: Word) -> bool {
    if left.op != right.op {
      return false;
    }
    self.matches_arguments(left.arguments(), right.arguments())
  }

  fn matches_arguments<const N: usize>(&self, left: [Argument; N], right: [Argument; N]) -> bool {
    left.into_iter().zip(right).all(|(a, b)| match (a, b) {
      (Argument::Constant(i), Argument::Constant(j)) => self.constant(i, j),
      (Argument::Upvalue(i), Argument::Upvalue(j)) => self.upvalues.get(i) == Some(&j),
      _ => a == b,
    })
  }

  fn constant(&self, left: usize, right: usize) -> bool {
    self
      .left
      .get(left)
      .is_some_and(|value| self.right.get(right) == Some(value))
  }
}
