//! Recover pre-test loops with a short-circuit condition.
use super::cfg::{BlockId, ControlFlowGraph};
use super::loops::{LoopAnalysis, LoopSpan};
use super::short_circuit::{GuardExpr, GuardReducer, MAX_GUARD_TERMS};
use crate::bytecode::Exit;
use crate::registers::Registers;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WhileRegion {
  pub entry: usize,
  pub condition: GuardExpr,
  pub body: usize,
  pub latch: usize,
  // A failed header can skip the close that a break runs after the latch.
  pub continuation: usize,
  pub threaded_back_edges: bool,
  pub after_entry_break: Option<usize>,
}

impl WhileRegion {
  pub fn break_target(&self) -> usize {
    self.latch + 1
  }
}

pub(super) fn recover<'a>(
  analysis: &'a LoopAnalysis<'_>,
) -> impl Iterator<Item = WhileRegion> + 'a {
  analysis
    .spans
    .iter()
    .copied()
    .filter_map(|span| while_region(analysis.graph, span))
}

fn while_region(graph: &ControlFlowGraph, span: LoopSpan) -> Option<WhileRegion> {
  let LoopSpan {
    header,
    latch,
    back_edges,
    ..
  } = span;
  let back_edge = &graph.blocks[latch];
  // A paired jump belongs to the closing test of a post-test loop.
  if graph.is_test_jump(latch) {
    return None;
  }

  let mut reducer = GuardReducer::new();
  let mut current = header;
  let mut last_guard = None;
  for _ in 0..MAX_GUARD_TERMS {
    let test = operand_value_join(graph, span, current).unwrap_or(current);
    let Some((next, jump)) = guard_edges(graph, span, test) else {
      break;
    };
    let term = GuardExpr::Test {
      start: graph.blocks[current].words.start,
      test: graph.blocks[test].terminator,
    };
    reducer.push(next, jump, term, GuardExpr::join);
    if let Some((exit, condition)) = reducer.reduced() {
      if span.is_guard_exit(exit) {
        last_guard = Some((condition.clone(), test, next, exit));
      }
    }
    current = next;
  }
  let (condition, last_test, body, exit) = last_guard?;
  // Resume immediately after a bypassed CLOSE. Its block may
  // include a jump that belongs to the enclosing loop.
  let continuation =
    graph.blocks[span.continuation].words.start + usize::from(exit != span.continuation);
  let after_entry_break = shared_break_continuation(graph, span, last_test, body);
  Some(WhileRegion {
    entry: graph.blocks[header].words.start,
    condition,
    body: graph.blocks[body].words.start,
    latch: back_edge.terminator,
    continuation,
    threaded_back_edges: back_edges > 1,
    after_entry_break,
  })
}

fn operand_value_join(graph: &ControlFlowGraph, span: LoopSpan, input: BlockId) -> Option<BlockId> {
  let block = &graph.blocks[input];
  if input != span.header
    && block
      .predecessors
      .iter()
      .any(|&pred| !(span.header..input).contains(&pred))
  {
    return None;
  }
  let (copy, fallback, join) = graph.paired_jump(input)?;
  let default = &graph.blocks[fallback];
  // A choice whose result stays in the tested slot uses TEST in
  // place of TESTSET. Its fallback must supply the same register.
  if !block.selects_value_with(default) {
    return None;
  }
  // A choice and its fallback can prepare any operand of a compound
  // guard. Both arms must reach the test through this private join.
  (join == fallback + 1
    && join < span.latch
    && default.predecessors.as_slice() == [input]
    && default.exit == Exit::Next
    && default.successors == [Some(join), None]
    && graph.blocks[join].predecessors.as_slice() == [copy, fallback])
  .then_some(join)
}

fn shared_break_continuation(
  graph: &ControlFlowGraph,
  span: LoopSpan,
  last_test: BlockId,
  next_test: BlockId,
) -> Option<usize> {
  if graph.blocks[next_test].predecessors.as_slice() != [last_test] {
    return None;
  }
  let (_, break_jump, after_break) = graph.test_pair(next_test)?;
  let jump = &graph.blocks[break_jump];
  // The next test jumps over a pure break. Its other edge and the
  // entry guard's exit both lead to the loop continuation.
  (after_break == break_jump + 1
    && after_break <= span.latch
    && jump.plain_jump
    && jump.words.start == jump.terminator
    && jump.predecessors.as_slice() == [next_test]
    && jump.successors == [Some(span.continuation), None]
    && jump.exit_writes == Registers::EMPTY)
    .then(|| graph.blocks[after_break].words.start)
}

fn guard_edges(
  graph: &ControlFlowGraph,
  span: LoopSpan,
  test: BlockId,
) -> Option<(BlockId, BlockId)> {
  let (_, next, target) = graph.test_pair(test)?;
  if next > span.latch
    || (target <= next || target > span.continuation) && !span.is_guard_exit(target)
    // Operand preparation can only be entered from earlier terms.
    || test != span.header
      && graph.blocks[test].predecessors.iter().any(|&pred| !(span.header..test).contains(&pred))
  {
    return None;
  }
  Some((next, target))
}
