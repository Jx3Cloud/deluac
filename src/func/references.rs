//! Compare executable references without changing registers or control flow.

use super::{Chunk, Constant, Function, LuaVersion, UpvalueBinding};
use crate::bytecode::{
  fields, BlockInstruction, Capture, ClosureBindings, Exit, InstructionGraph, Operand, Operation,
  RegisterValue, Store, Test,
};

const B_MASK: u32 = 511 << 23;
const C_MASK: u32 = 511 << 14;

impl Chunk {
  /// Check whether every instruction has the same operands after resolving
  /// constants by value and upvalues by their enclosing closure bindings.
  /// Register slots, control flow, prototype order, and numeric representation
  /// must agree. Debug information and unreferenced constants are outside this
  /// comparison.
  pub fn matches_after_resolving_references(&self, other: &Self) -> bool {
    self.version() == other.version()
      && self.main.bindings == other.main.bindings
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
    for (pc, (&a, &b)) in left.code.iter().zip(&right.code).enumerate() {
      let loadkx = pc > 0 && left.code[pc - 1] & 63 == 2;
      if !references.matches_prototype_word(left.version(), a, b, loadkx) {
        return None;
      }
    }
    for ((a, b), mapping) in left
      .children
      .iter()
      .zip(&right.children)
      .zip(&mut child_maps)
    {
      let captures = |child: &Function, slots: &[usize]| -> Option<Vec<Capture>> {
        child
          .bindings
          .as_ref()?
          .iter()
          .map(|binding| match *binding {
            UpvalueBinding::Stack(r) if r < left.signature[3] => Some(Capture::Local(r.into())),
            UpvalueBinding::Outer(i) => Some(Capture::Up(*slots.get(usize::from(i))?)),
            _ => None,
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
  let left_lift = left.for_lift().ok()?;
  let right_lift = right.for_lift().ok()?;
  let left_graph = InstructionGraph::new(&left_lift);
  let right_graph = InstructionGraph::new(&right_lift);
  for (a, b) in left_graph
    .lift_block(0..len)
    .zip(right_graph.lift_block(0..len))
  {
    let (a, b) = (a.ok()?, b.ok()?);
    if a.pc != b.pc || a.end != b.end || a.exit != b.exit || !valid_targets(a, &left_graph) {
      return None;
    }
    if !references.matches_word(a.operation, left.code[a.pc], right.code[b.pc]) {
      return None;
    }
    let left_payload = &left.code[a.pc + 1..a.end];
    let right_payload = &right.code[b.pc + 1..b.end];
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
  payload: &[u32],
  upvalues: &[usize],
  stack: usize,
) -> Option<Vec<(Capture, u32)>> {
  bindings
    .iter()
    .zip(payload)
    .map(|(binding, word)| {
      let capture = match binding.ok()? {
        Capture::Local(register) if register < stack => Capture::Local(register),
        Capture::Up(index) => Capture::Up(*upvalues.get(index)?),
        _ => return None,
      };
      Some((capture, word & !B_MASK))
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
  fn matches_prototype_word(
    &self,
    version: LuaVersion,
    left: u32,
    right: u32,
    loadkx: bool,
  ) -> bool {
    let (op, a, b, c, bx) = fields(left);
    let (other_op, ra, rb, rc, rbx) = fields(right);
    if op != other_op {
      return false;
    }
    use crate::bytecode::normalize::{prototype_opcode, IDIV, SHR};
    let Some(op) = prototype_opcode(version, op) else {
      return false;
    };
    let same_b = || self.operand(Operand::decode(b), rb);
    let same_c = || self.operand(Operand::decode(c), rc);
    match op {
      1 => a == ra && self.constant(bx, rbx),
      5 | 9 => a == ra && self.upvalues.get(b) == Some(&rb) && c == rc,
      6 => a == ra && self.upvalues.get(b) == Some(&rb) && same_c(),
      7 | 12 => a == ra && b == rb && same_c(),
      8 => self.upvalues.get(a) == Some(&ra) && same_b() && same_c(),
      10 | 13..=18 | 24..=26 | IDIV..=SHR => a == ra && same_b() && same_c(),
      39 if loadkx => self.constant((left >> 6) as usize, (right >> 6) as usize),
      _ => left == right,
    }
  }

  fn matches_word(&self, operation: Operation<'_>, left: u32, right: u32) -> bool {
    let (_, _, b, c, bx) = fields(right);
    let (mask, matches) = match operation {
      Operation::Load {
        value: RegisterValue::Constant(index) | RegisterValue::Global(index),
        ..
      }
      | Operation::Store(Store::Global { name: index, .. }) => {
        (B_MASK | C_MASK, self.constant(index, bx))
      }
      Operation::Load {
        value: RegisterValue::Upvalue(index),
        ..
      }
      | Operation::Store(Store::Upvalue { index, .. }) => {
        (B_MASK, self.upvalues.get(index) == Some(&b))
      }
      Operation::Load {
        value: RegisterValue::Field { key, .. },
        ..
      }
      | Operation::Method { key, .. } => (C_MASK, self.operand(key, c)),
      Operation::Store(Store::Field {
        key: first,
        value: second,
        ..
      })
      | Operation::Load {
        value:
          RegisterValue::Arithmetic {
            left: first,
            right: second,
            ..
          },
        ..
      }
      | Operation::Test(Test::Compare {
        left: first,
        right: second,
        ..
      }) => (
        B_MASK | C_MASK,
        self.operand(first, b) && self.operand(second, c),
      ),
      _ => (0, true),
    };
    matches && left & !mask == right & !mask
  }

  fn operand(&self, left: Operand, right: usize) -> bool {
    match left {
      Operand::Register(register) => register == right,
      Operand::Constant(index) => right
        .checked_sub(256)
        .is_some_and(|right| self.constant(index, right)),
    }
  }

  fn constant(&self, left: usize, right: usize) -> bool {
    self
      .left
      .get(left)
      .is_some_and(|value| self.right.get(right) == Some(value))
  }
}
