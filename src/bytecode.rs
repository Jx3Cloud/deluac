//! Register instructions and control-flow edges before source reconstruction.
use crate::registers::Registers;
use std::collections::BTreeSet;
use std::ops::Range;

mod block;
mod effects;
#[cfg(any(feature = "lua54", feature = "lua55"))]
mod lower_modern;
#[cfg(any(feature = "lua54", feature = "lua55"))]
mod modern;
#[cfg(any(feature = "lua52", feature = "lua53"))]
mod normalize;
mod opcode;
mod prototype;
#[cfg(any(
  feature = "lua52",
  feature = "lua53",
  feature = "lua54",
  feature = "lua55"
))]
mod relocate;
#[cfg(any(feature = "lua54", feature = "lua55"))]
mod temporaries;
pub(crate) use block::{
  Arity, BlockInstruction, Capture, ClosureBindings, Comparison, Exit, ListBatch, Operation,
  RegisterCopy, RegisterValue, Store, Test, TestSet, Unary, Values,
};
pub(crate) use opcode::{
  decode_words, fields, jump_distance, jump_target, wire_instructions, Argument, Arithmetic,
  Fields, Op, Operand, Word, WordOrigin,
};
pub(crate) use prototype::{NormalizedCode, NormalizedPrototype, Varargs};

pub(crate) const FIELDS_PER_SETLIST: usize = 50;

#[cfg(all(test, feature = "lua51"))]
mod tests;

/// Instruction starts are keyed by their normalized word offsets. Extra words
/// belonging to CLOSURE or SETLIST never become graph vertices.
pub(crate) struct InstructionGraph<'a> {
  code: &'a [Word],
  instructions: Vec<Option<Instruction<'a>>>,
}

#[derive(Clone, Copy)]
pub(crate) struct InstructionFlow {
  pub reads: Registers,
  // Each successor carries the registers overwritten specifically on its edge.
  pub successors: [Option<(usize, Registers)>; 2],
}

pub(crate) struct Instruction<'a> {
  pub end: usize,
  pub flow: InstructionFlow,
  pub operation: Operation<'a>,
  exit: Exit,
}

impl Instruction<'_> {
  // An instruction with a skipped successor can define a different set
  // of registers on each path. Only a single fallthrough proves a write.
  pub fn fallthrough_writes(&self) -> Option<Registers> {
    let [Some((next, writes)), None] = self.flow.successors else {
      return None;
    };
    (next == self.end).then_some(writes)
  }

  pub fn possible_writes(&self) -> Registers {
    self
      .flow
      .successors
      .iter()
      .flatten()
      .fold(Registers::EMPTY, |slots, (_, writes)| slots | *writes)
  }
}

impl<'a> InstructionGraph<'a> {
  pub fn new(function: &'a NormalizedPrototype<'a>) -> Self {
    Self::for_code(&function.code)
  }

  pub fn for_code(code: &'a NormalizedCode<'a>) -> Self {
    let mut instructions: Vec<Option<Instruction<'a>>> =
      std::iter::repeat_with(|| None).take(code.len()).collect();
    let mut pc = 0;
    while pc < code.len() {
      let operands @ (op, _, _, _, bx) = fields(code[pc]);
      let extra = match op {
        _ if code[pc].has_extra() => 1,
        Op::Closure => match code.capture_count(bx) {
          Some(count) => count,
          None => {
            pc += 1;
            continue;
          }
        },
        _ => 0,
      };
      let end = pc + 1 + extra;
      if end > code.len() {
        break;
      }
      instructions[pc] =
        block::decode(code, pc, end, operands).map(|(operation, exit)| Instruction {
          end,
          flow: effects::flow(operation, exit, end, code.compiler.loops),
          operation,
          exit,
        });
      pc = end;
    }
    Self { code, instructions }
  }

  pub fn at(&self, pc: usize) -> Option<&Instruction<'a>> {
    self.instructions.get(pc)?.as_ref()
  }

  pub fn iter(&self) -> impl DoubleEndedIterator<Item = (usize, &Instruction<'a>)> {
    self
      .instructions
      .iter()
      .enumerate()
      .filter_map(|(pc, instruction)| instruction.as_ref().map(|instruction| (pc, instruction)))
  }

  /// Definitions executed on entry through a straight-line prefix.
  /// The graph skips closure bindings and other payload words.
  pub fn linear_writes(&self, setup: Range<usize>) -> Option<Registers> {
    let mut writes = Registers::EMPTY;
    let mut pc = setup.start;
    while pc < setup.end {
      let instruction = self.at(pc)?;
      writes |= instruction.fallthrough_writes()?;
      pc = instruction.end;
    }
    (pc == setup.end).then_some(writes)
  }

  /// Include writes on either exit of a conditional instruction.
  pub fn possible_writes(&self, range: Range<usize>) -> Option<Registers> {
    self
      .lift_block(range)
      .try_fold(Registers::EMPTY, |writes, step| {
        Some(writes | self.at(step.ok()?.pc)?.possible_writes())
      })
  }

  pub fn block_boundaries(&self) -> BTreeSet<usize> {
    let mut starts = BTreeSet::from([0, self.code.len()]);
    for (_, instruction) in self.iter() {
      if instruction.exit != Exit::Next {
        starts.insert(instruction.end);
        starts.extend(
          instruction
            .flow
            .successors
            .into_iter()
            .flatten()
            .map(|(next, _)| next),
        );
      }
    }
    starts
  }

  // Propagate captures until a CLOSE or return. A loop back edge
  // can carry an open capture to an earlier instruction.
  pub fn open_captures(&self) -> Vec<Registers> {
    self.open_captures_with_jump_closes(|_| None)
  }

  pub fn open_captures_with_jump_closes(
    &self,
    jump_close: impl Fn(usize) -> Option<usize>,
  ) -> Vec<Registers> {
    let mut open = vec![Registers::EMPTY; self.code.len()];
    let mut work = Vec::new();
    for (pc, instruction) in self.iter() {
      if matches!(self.code[pc].op, Op::Closure | Op::Tbc) {
        work.push((instruction.end, instruction.flow.reads));
      }
    }
    while let Some((pc, bits)) = work.pop() {
      let Some(seen) = open.get_mut(pc) else {
        continue;
      };
      let bits = bits & !*seen;
      if bits == Registers::EMPTY {
        continue;
      }
      *seen |= bits;
      let Some(instruction) = self.at(pc) else {
        continue;
      };
      let (op, a, ..) = fields(self.code[pc]);
      let close = match op {
        Op::Close => Some(a),
        Op::Jmp => jump_close(pc),
        _ => None,
      };
      let bits = close.map_or(bits, |base| bits & Registers::below(base));
      work.extend(
        instruction
          .flow
          .successors
          .into_iter()
          .flatten()
          .map(|(next, _)| (next, bits)),
      );
    }
    open
  }

  pub fn captures_in(&self, pcs: Range<usize>) -> Registers {
    pcs.fold(Registers::EMPTY, |slots, pc| match self.at(pc) {
      Some(instruction)
        if matches!(
          instruction.operation,
          Operation::Closure { .. } | Operation::ToClose(_)
        ) =>
      {
        slots | instruction.flow.reads
      }
      _ => slots,
    })
  }

  pub fn open_input(&self, pc: usize) -> Option<usize> {
    self.at(pc)?.operation.open_input()
  }

  pub fn open_result(&self, pc: usize) -> Option<usize> {
    self.at(pc)?.operation.open_result()
  }

  /// Include every reachable instruction's payload in the prefix. A native
  /// callee can resume execution at the RETURN following a TAILCALL.
  pub fn stays_in_prefix(&self, length: usize) -> bool {
    let mut seen = vec![false; length];
    let mut pending = vec![0];
    while let Some(pc) = pending.pop() {
      let Some(visited) = seen.get_mut(pc) else {
        return false;
      };
      if std::mem::replace(visited, true) {
        continue;
      }
      let Some(instruction) = self.at(pc) else {
        return false;
      };
      if instruction.end > length {
        return false;
      }
      if let Exit::TailCall { resume } = instruction.exit {
        pending.push(resume);
      }
      pending.extend(
        instruction
          .flow
          .successors
          .into_iter()
          .flatten()
          .map(|(next, _)| next),
      );
    }
    true
  }

  // Solve liveness once per prototype. A later read can reach its producer
  // through arbitrarily many branches or loop visits. Only overwrites on the
  // traversed edge stop propagation.
  pub(crate) fn live_registers(
    &self,
    flow_at: impl Fn(usize) -> Option<InstructionFlow>,
  ) -> Vec<Registers> {
    let n = self.code.len();
    let mut live = vec![Registers::EMPTY; n];
    let mut predecessors = vec![Vec::new(); n];
    for (pc, here) in live.iter_mut().enumerate() {
      let Some(flow) = flow_at(pc) else {
        *here = Registers::ALL;
        continue;
      };
      *here = flow.reads;
      for (next, writes) in flow.successors.into_iter().flatten() {
        if let Some(pred) = predecessors.get_mut(next) {
          pred.push((pc, writes));
        } else {
          *here |= !writes;
        }
      }
    }
    for (pc, incoming) in predecessors.iter().enumerate() {
      // An open consumer gets the upper part of its input from the
      // preceding call or vararg. Those inputs do not read older slot
      // values. At a shared entry, keep the conservative read set.
      let [(previous, _)] = incoming.as_slice() else {
        continue;
      };
      if *previous + 1 != pc {
        continue;
      }
      let Some(consumer) = self.open_input(pc) else {
        continue;
      };
      let Some(producer) = self.open_result(*previous) else {
        continue;
      };
      if producer >= consumer {
        live[pc] &= Registers::below(producer);
      }
    }
    let mut work: Vec<_> = (0..n).collect();
    let mut queued = vec![true; n];
    while let Some(pc) = work.pop() {
      queued[pc] = false;
      for &(pred, writes) in &predecessors[pc] {
        let arriving = live[pc] & !writes & !live[pred];
        if arriving != Registers::EMPTY {
          live[pred] |= arriving;
          if !queued[pred] {
            work.push(pred);
            queued[pred] = true;
          }
        }
      }
    }
    live
  }
}
