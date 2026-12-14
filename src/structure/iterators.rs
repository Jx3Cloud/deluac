//! Recover the entry and latch of Lua's numeric and generic iterator loops.
use super::cfg::{BlockId, ControlFlowGraph, IteratorInstruction};
use crate::registers::Registers;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IteratorKind {
  Numeric,
  Generic { count: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IteratorRegion {
  pub entry: usize,
  pub base: usize,
  pub body: Range<usize>,
  pub continuation: usize,
  pub external_label: Option<usize>,
  pub kind: IteratorKind,
}

pub(super) fn recover(graph: &ControlFlowGraph) -> impl Iterator<Item = IteratorRegion> + '_ {
  (0..graph.blocks.len()).filter_map(|entry| iterator_region(graph, entry))
}

fn iterator_region(graph: &ControlFlowGraph, entry: BlockId) -> Option<IteratorRegion> {
  let prepare = &graph.blocks[entry];
  let [Some(latch), None] = prepare.successors else {
    return None;
  };
  let body = entry + 1;
  if latch < body {
    return None;
  }
  let advance = &graph.blocks[latch];
  let (base, kind, continuation) = match (prepare.iterator, advance.iterator) {
    (
      Some(IteratorInstruction::PrepareNumeric { base }),
      Some(IteratorInstruction::AdvanceNumeric { base: advance_base }),
    ) if base == advance_base => {
      let [Some(taken), Some(continuation)] = advance.successors else {
        return None;
      };
      if taken != body || continuation != latch + 1 {
        return None;
      }
      (base, IteratorKind::Numeric, continuation)
    }
    (None, Some(IteratorInstruction::AdvanceGeneric { base, count }))
      if count > 0
        && prepare.plain_jump
        && prepare.exit_writes == Registers::EMPTY
        && !graph.is_test_jump(entry) =>
    {
      let (_, continuation, taken) = graph.paired_jump(latch)?;
      if taken != body {
        return None;
      }
      (base, IteratorKind::Generic { count }, continuation)
    }
    _ => return None,
  };
  let mut iterator = IteratorRegion {
    entry: prepare.terminator,
    base,
    body: graph.blocks[body].words.start..advance.terminator,
    continuation: graph.blocks[continuation].words.start,
    kind,
    external_label: None,
  };
  check_iterator_boundaries(graph, entry, body..continuation, latch, &mut iterator)?;
  Some(iterator)
}

fn check_iterator_boundaries(
  graph: &ControlFlowGraph,
  entry: BlockId,
  region: Range<BlockId>,
  latch: BlockId,
  iterator: &mut IteratorRegion,
) -> Option<()> {
  let mut exits = vec![region.end];
  // The compiler can forward a break through the jump after an iterator.
  // Only an instruction-free edge after the loop can supply that alias.
  while let Some(&last) = exits.last() {
    let block = &graph.blocks[last];
    let [Some(next), None] = block.successors else {
      break;
    };
    if !block.plain_jump
      || block.words.start != block.terminator
      || block.exit_writes != Registers::EMPTY
      || exits.contains(&next)
      || region.contains(&next)
      || exits.len() >= 16
    {
      break;
    }
    exits.push(next);
  }
  for id in region.clone() {
    let block = &graph.blocks[id];
    if !block
      .predecessors
      .iter()
      .all(|pred| region.contains(pred) || *pred == entry && id == latch)
    {
      return None;
    }
    for next in block.successors.into_iter().flatten() {
      if region.contains(&next) || exits.contains(&next) {
        continue;
      }
      if !block.plain_jump {
        return None;
      }
      // A conditional goto can jump directly to an enclosing latch.
      if next >= region.end && is_enclosing_latch(graph, next, entry) {
        continue;
      }
      // A loop can also jump past its ordinary exit or back to a label
      // before the control expressions. The lifter must be able to put
      // that label in the surrounding block.
      let at = graph.blocks[next].words.start;
      if (next <= region.end && at >= iterator.entry)
        || *iterator.external_label.get_or_insert(at) != at
      {
        return None;
      }
    }
  }
  Some(())
}

// A goto can leave several nested iterators to resume an enclosing
// one. Its step block identifies the right loop to receive the label.
fn is_enclosing_latch(graph: &ControlFlowGraph, next: BlockId, inner: BlockId) -> bool {
  let next = next + usize::from(graph.blocks[next].single_close);
  let Some(block) = graph.blocks.get(next) else {
    return false;
  };
  let taken = match block.iterator {
    Some(IteratorInstruction::AdvanceNumeric { .. }) => block.successors[0],
    Some(IteratorInstruction::AdvanceGeneric { .. }) => {
      graph.paired_jump(next).map(|(_, _, taken)| taken)
    }
    _ => None,
  };
  taken.is_some_and(|head| head <= inner)
}
