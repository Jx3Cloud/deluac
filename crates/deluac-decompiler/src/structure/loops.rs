//! Common control-flow analysis for the loop recovery passes.
use super::cfg::{BlockId, ControlFlowGraph};
use super::dominators::Dominators;
use crate::bytecode::Exit;
use crate::registers::Registers;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct LoopSpan {
  pub header: BlockId,
  pub latch: BlockId,
  pub continuation: BlockId,
  pub back_edges: usize,
  after_break_close: Option<BlockId>,
}

impl LoopSpan {
  pub(super) fn is_guard_exit(self, target: BlockId) -> bool {
    target == self.continuation || Some(target) == self.after_break_close
  }
}

pub(super) struct LoopAnalysis<'a> {
  pub graph: &'a ControlFlowGraph,
  pub spans: Vec<LoopSpan>,
}

impl<'a> LoopAnalysis<'a> {
  pub fn new(graph: &'a ControlFlowGraph) -> Self {
    let spans = if graph.blocks.iter().any(|block| {
      matches!(block.exit, Exit::Jump(target) if target <= block.words.start)
        && block.exit_writes == Registers::EMPTY
    }) {
      loop_spans(graph, &Dominators::compute(graph))
    } else {
      Vec::new()
    };
    Self { graph, spans }
  }
}

fn loop_spans(graph: &ControlFlowGraph, dominators: &Dominators) -> Vec<LoopSpan> {
  let mut by_header = BTreeMap::<_, Vec<_>>::new();
  for (latch, block) in graph.blocks.iter().enumerate() {
    if let Exit::Jump(entry) = block.exit {
      if let Some(header) = graph.block_at(entry) {
        if block.exit_writes == Registers::EMPTY
          && header <= latch
          && dominators.dominates(header, latch)
        {
          by_header.entry(header).or_default().push(latch);
        }
      }
    }
  }
  let mut spans = Vec::new();
  for (header, latches) in by_header {
    // Nested loops can share a header. Check each lexical span against
    // its own continuation, including the back edges within that span.
    for (index, &latch) in latches.iter().enumerate().rev() {
      let Some(continuation) = graph.block_at(graph.blocks[latch].words.end) else {
        continue;
      };
      // A while header can skip the CLOSE that a break takes after
      // the latch. Keep both destinations and only accept a bypass
      // when every entry to the close comes from this loop.
      let exit = &graph.blocks[continuation];
      // When the inner loop ends an enclosing while body, that
      // CLOSE can share its block with the outer back edge. A failed
      // header jumps through both instructions to the outer header.
      let closes_before_latch = exit.close_before_jump.is_some()
        && exit.plain_jump
        && exit.successors[0]
          .is_some_and(|outer| outer < header && dominators.dominates(outer, header));
      let after_break_close = if (exit.single_close || closes_before_latch)
        && graph.blocks[latch].plain_jump
        && !graph.is_test_jump(latch)
        && !exit.predecessors.is_empty()
        && exit
          .predecessors
          .iter()
          .all(|id| (header..=latch).contains(id))
      {
        exit.successors[0]
      } else {
        None
      };
      let span = LoopSpan {
        after_break_close,
        header,
        latch,
        continuation,
        back_edges: index + 1,
      };
      if has_structured_exits(graph, span, &latches[..=index]) {
        spans.push(span);
      }
    }
  }
  spans
}

fn has_structured_exits(graph: &ControlFlowGraph, span: LoopSpan, back_edges: &[BlockId]) -> bool {
  let LoopSpan {
    header,
    latch,
    continuation,
    ..
  } = span;
  // Require a single entry. A standalone jump can leave a nested loop
  // for a label in an enclosing block. The lift must still resolve it
  // and respect all declarations on the way to its target.
  let region = header..=latch;
  region.clone().all(|id| {
    let block = &graph.blocks[id];
    let single_entry = id == header || block.predecessors.iter().all(|pred| region.contains(pred));
    single_entry
      && block.successors.into_iter().flatten().all(|next| {
        next == continuation
          || graph.allow_loop_transfers
            && !region.contains(&next)
            && block.plain_jump
            && !graph.is_test_jump(id)
          || (Some(next) == span.after_break_close && graph.is_test_jump(id))
          || (region.contains(&next) && (next != header || back_edges.binary_search(&id).is_ok()))
      })
  })
}
