use crate::bytecode::{Exit, InstructionGraph, Operation, RegisterCopy, Test};
use crate::registers::Registers;
use std::ops::Range;

pub(super) type BlockId = usize;

#[derive(Clone, Copy)]
pub(super) enum IteratorInstruction {
  PrepareNumeric { base: usize },
  AdvanceNumeric { base: usize },
  AdvanceGeneric { base: usize, count: usize },
}

// The last instruction can select a value on its jump edge, test a
// value in place, or supply the alternative at a subsequent join.
enum BlockValue {
  Copy(RegisterCopy),
  Test(usize),
  Write(usize),
}

pub(super) struct Block {
  pub words: Range<usize>,
  pub terminator: usize,
  pub exit: Exit,
  pub plain_jump: bool,
  pub loop_transfer: bool,
  pub exit_writes: Registers,
  value: Option<BlockValue>,
  pub close_before_jump: Option<usize>,
  pub single_close: bool,
  pub iterator: Option<IteratorInstruction>,
  pub successors: [Option<BlockId>; 2],
  pub predecessors: Vec<BlockId>,
}

impl Block {
  pub(super) fn on_jump_copy(&self) -> Option<RegisterCopy> {
    match self.value {
      Some(BlockValue::Copy(copy)) => Some(copy),
      _ => None,
    }
  }

  pub(super) fn selects_value_with(&self, fallback: &Block) -> bool {
    match (&self.value, &fallback.value) {
      (Some(BlockValue::Copy(_)), _) => true,
      (Some(BlockValue::Test(source)), Some(BlockValue::Write(dst))) => source == dst,
      _ => false,
    }
  }
}

pub(crate) struct ControlFlowGraph {
  pub(super) blocks: Vec<Block>,
  starts: Vec<Option<BlockId>>,
}

impl ControlFlowGraph {
  pub fn with_loop_transfers(mut self, mut allow: impl FnMut(usize) -> bool) -> Self {
    for block in &mut self.blocks {
      block.loop_transfer = block.plain_jump && allow(block.terminator);
    }
    self
  }

  pub fn for_regions(graph: &InstructionGraph<'_>) -> Option<Self> {
    graph
      .iter()
      .any(|(pc, ins)| match ins.flow.successors {
        [Some(_), Some(_)] => true,
        [Some((target, writes)), None] => target < pc && writes == Registers::EMPTY,
        _ => false,
      })
      .then(|| Self::build(graph))
      .flatten()
  }

  pub fn build(graph: &InstructionGraph<'_>) -> Option<Self> {
    let boundaries: Vec<_> = graph.block_boundaries().into_iter().collect();
    let mut starts = vec![None; *boundaries.last()?];
    for (id, &start) in boundaries[..boundaries.len() - 1].iter().enumerate() {
      starts[start] = Some(id);
    }
    let block_at = |pc: usize| starts.get(pc).copied().flatten();
    let mut blocks = Vec::new();
    for bounds in boundaries.windows(2) {
      let words = bounds[0]..bounds[1];
      let terminator = graph.lift_block(words.clone()).last()?.ok()?;
      let targets = match terminator.exit {
        Exit::Next => [Some(terminator.end), None],
        Exit::Jump(target) => [Some(target), None],
        Exit::Branch { taken, skipped } => [Some(taken), Some(skipped)],
        Exit::Return => [None, None],
        Exit::TailCall { resume } => [Some(resume), None],
      };
      let successors = [
        map_target(targets[0], block_at)?,
        map_target(targets[1], block_at)?,
      ];
      let close_before_jump =
        if matches!(terminator.exit, Exit::Jump(_)) && terminator.pc == words.start + 1 {
          match graph.lift(words.start).ok()?.operation {
            Operation::Close(base) => Some(base),
            _ => None,
          }
        } else {
          None
        };
      let iterator = match terminator.operation {
        Operation::ForPrepare(base) => Some(IteratorInstruction::PrepareNumeric { base }),
        Operation::ForStep(base) => Some(IteratorInstruction::AdvanceNumeric { base }),
        Operation::IteratorStep { base, results } => Some(IteratorInstruction::AdvanceGeneric {
          base,
          count: results,
        }),
        _ => None,
      };
      blocks.push(Block {
        loop_transfer: false,
        single_close: matches!(terminator.operation, Operation::Close(_))
          && terminator.pc == words.start,
        words,
        terminator: terminator.pc,
        exit: terminator.exit,
        plain_jump: matches!(terminator.operation, Operation::Jump),
        close_before_jump,
        iterator,
        value: match terminator.operation {
          Operation::TestSet(test) => Some(BlockValue::Copy(test.copy)),
          Operation::Test(Test::Truth { register, .. }) => Some(BlockValue::Test(register)),
          _ => terminator.value_destination().map(BlockValue::Write),
        },
        exit_writes: graph
          .at(terminator.pc)?
          .flow
          .successors
          .into_iter()
          .flatten()
          .fold(Registers::EMPTY, |writes, (_, edge_writes)| {
            writes | edge_writes
          }),
        successors,
        predecessors: Vec::new(),
      });
    }
    for id in 0..blocks.len() {
      for next in blocks[id].successors.into_iter().flatten() {
        blocks[next].predecessors.push(id);
      }
    }
    Some(Self { blocks, starts })
  }

  pub(super) fn block_at(&self, pc: usize) -> Option<BlockId> {
    self.starts.get(pc).copied().flatten()
  }

  pub(super) fn paired_test_block_at(&self, pc: usize) -> Option<BlockId> {
    let id = self.block_at(pc + 1)?.checked_sub(1)?;
    (self.blocks[id].terminator == pc).then_some(id)
  }

  /// Only the instructions in this block are guaranteed to run immediately
  /// before the test. A jump to the test itself leaves an empty prefix.
  pub(crate) fn test_setup(&self, pc: usize) -> Option<Range<usize>> {
    let id = self.paired_test_block_at(pc)?;
    // TESTSET can also end in a private jump. Its conditional copy is
    // outside this setup, and is handled separately by value lifting.
    self.paired_jump(id)?;
    Some(self.blocks[id].words.start..pc)
  }

  // A TESTSET writes its selected operand only on the edge through
  // its paired jump. A second test at the join reads that completed
  // value, even if the fallthrough is a separate calculation.
  pub(crate) fn receives_test_copy(&self, pc: usize, register: usize) -> bool {
    let Some(join) = self.block_at(pc) else {
      return false;
    };
    self.blocks[join].predecessors.iter().any(|&jump| {
      let [test] = self.blocks[jump].predecessors.as_slice() else {
        return false;
      };
      *test < join
        && self.blocks[*test]
          .on_jump_copy()
          .is_some_and(|copy| copy.destination == register)
        && self
          .paired_jump(*test)
          .is_some_and(|(paired, _, target)| paired == jump && target == join)
    })
  }

  pub(crate) fn has_private_test_set_jump(&self, pc: usize) -> bool {
    self
      .paired_test_block_at(pc)
      .is_some_and(|id| self.blocks[id].on_jump_copy().is_some() && self.paired_jump(id).is_some())
  }

  pub(super) fn test_pair(&self, test: BlockId) -> Option<(BlockId, BlockId, BlockId)> {
    if self.blocks.get(test)?.exit_writes != Registers::EMPTY {
      return None;
    }
    self.paired_jump(test)
  }

  pub(super) fn paired_jump(&self, test: BlockId) -> Option<(BlockId, BlockId, BlockId)> {
    let block = self.blocks.get(test)?;
    let [Some(paired), Some(next)] = block.successors else {
      return None;
    };
    let jump = &self.blocks[paired];
    let (Exit::Jump(_), [Some(target), None]) = (jump.exit, jump.successors) else {
      return None;
    };
    (jump.plain_jump
      && paired == test + 1
      && next == paired + 1
      && jump.predecessors.as_slice() == [test]
      && jump.exit_writes == Registers::EMPTY)
      .then_some((paired, next, target))
  }

  pub(super) fn is_test_jump(&self, id: BlockId) -> bool {
    let jump = &self.blocks[id];
    jump.predecessors.iter().any(|&pred| {
      let test = &self.blocks[pred];
      test.terminator + 1 == jump.terminator && test.exit.branch().is_some()
    })
  }

  // A test followed by an unconditional jump can skip a block
  // retained between the jump and both destinations. Return the
  // test's destination followed by the other jump's destination.
  pub fn skipped_arm_targets(&self, pc: usize) -> Option<(usize, usize)> {
    let test = self.paired_test_block_at(pc.checked_sub(2)?)?;
    let (_, fall, taken) = self.test_pair(test)?;
    let jump = &self.blocks[fall];
    let other = jump.successors[0]?;
    (jump.plain_jump
      && jump.terminator == pc
      && fall + 1 < taken.min(other)
      && self.blocks[fall + 1].predecessors.is_empty())
    .then_some((
      self.blocks[taken].words.start,
      self.blocks[other].words.start,
    ))
  }

  /// Three unconditional jumps visit blocks in the order A, C, B, D
  /// when the compiler emitted A, B, C, D. Preserve the destinations
  /// so that the lifter can distinguish C to B from a loop latch.
  pub fn reordered_jumps(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
    let jump = |id: BlockId| {
      let block = &self.blocks[id];
      if !block.plain_jump || self.is_test_jump(id) {
        return None;
      }
      block.successors[0]
    };
    self.blocks.iter().enumerate().filter_map(move |(a, _)| {
      let c = jump(a)?;
      if c <= a + 1 {
        return None;
      }
      let b = jump(c)?;
      if !(a < b && b < c) {
        return None;
      }
      let d = jump(b)?;
      (c < d).then(|| [c, b, d].map(|id| self.blocks[id].words.start))
    })
  }

  pub(super) fn reverse_postorder(&self) -> Vec<BlockId> {
    let mut order = Vec::new();
    let mut visited = vec![false; self.blocks.len()];
    let mut pending = vec![(0, false)];
    while let Some((block, complete)) = pending.pop() {
      if complete {
        order.push(block);
      } else if let Some(seen) = visited.get_mut(block) {
        if !std::mem::replace(seen, true) {
          pending.push((block, true));
          pending.extend(
            self.blocks[block]
              .successors
              .into_iter()
              .flatten()
              .map(|next| (next, false)),
          );
        }
      }
    }
    order.reverse();
    order
  }
}

fn map_target(
  target: Option<usize>,
  find: impl Fn(usize) -> Option<BlockId>,
) -> Option<Option<BlockId>> {
  match target {
    Some(pc) => Some(Some(find(pc)?)),
    None => Some(None),
  }
}
