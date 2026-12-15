//! Recover post-test loops and the paths that end each iteration.
use super::cfg::{BlockId, ControlFlowGraph};
use super::loops::{LoopAnalysis, LoopSpan};
use super::short_circuit::{GuardExpr, GuardReducer, ShortCircuit, MAX_GUARD_TERMS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RepeatExit {
  Direct,
  Close {
    done: usize,
    restart: usize,
    latch: usize,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RepeatRegion {
  pub entry: usize,
  pub condition: GuardExpr,
  pub exit: RepeatExit,
  pub continuation: usize,
}

struct ClosingTests {
  first: BlockId,
  last: BlockId,
  done: BlockId,
  restart: BlockId,
  exit: RepeatExit,
}

pub(super) fn recover<'a>(
  analysis: &'a LoopAnalysis<'_>,
) -> impl Iterator<Item = RepeatRegion> + 'a {
  analysis
    .spans
    .chunk_by(|left, right| left.header == right.header)
    .flat_map(|spans| repeat_regions(analysis.graph, spans))
}

fn repeat_regions(graph: &ControlFlowGraph, spans: &[LoopSpan]) -> Vec<RepeatRegion> {
  let mut regions = Vec::new();
  for &span in spans {
    let Some(tests) = closing_tests(graph, span) else {
      continue;
    };
    if (tests.last - tests.first) / 2 >= MAX_GUARD_TERMS {
      // A partial guard can turn the early tests into an inner repeat and
      // hide its locals from the remaining tests. Leave the group intact.
      return Vec::new();
    }
    let conditions = closing_value_guard(graph, span.header, &tests)
      .into_iter()
      .chain(
        (tests.first..=tests.last)
          .step_by(2)
          .filter_map(|start| closing_guard(graph, start, tests.done, tests.restart)),
      );
    regions.extend(conditions.map(|condition| RepeatRegion {
      entry: graph.blocks[span.header].words.start,
      condition,
      exit: tests.exit,
      continuation: graph.blocks[span.continuation].words.start,
    }));
  }
  regions
}

// A short-circuit operand can join before the final test, interrupting
// the adjacent pairs recognized by closing_tests. Try the entire region
// between the early exit and the latch as one operand. Its lowering must
// consume every instruction and leave no live writes on either edge.
fn closing_value_guard(
  graph: &ControlFlowGraph,
  header: BlockId,
  tests: &ClosingTests,
) -> Option<GuardExpr> {
  let last = &graph.blocks[tests.last];
  if tests.first != tests.last || last.predecessors.len() < 2 {
    return None;
  }
  let first = graph.blocks[tests.done]
    .predecessors
    .iter()
    .rev()
    .find_map(|&jump| {
      let test = jump.checked_sub(1)?;
      let (_, next, target) = graph.test_pair(test)?;
      (test >= header && next < tests.last && target == tests.done).then_some(test)
    })?;
  if (tests.last - first) / 2 >= MAX_GUARD_TERMS {
    return None;
  }
  let start = first + 2;
  if (start..=tests.last).any(|id| {
    graph.blocks[id]
      .predecessors
      .iter()
      .any(|pred| !(first..id).contains(pred))
  }) {
    return None;
  }
  Some(GuardExpr::join(
    ShortCircuit::Or,
    GuardExpr::Test {
      start: graph.blocks[first].words.start,
      test: graph.blocks[first].terminator,
    },
    GuardExpr::Test {
      start: graph.blocks[start].words.start,
      test: last.terminator,
    },
  ))
}

fn closing_tests(graph: &ControlFlowGraph, span: LoopSpan) -> Option<ClosingTests> {
  let (done, restart, exit) = repeat_exit(graph, span)?;
  let last = done.checked_sub(2).filter(|&last| last >= span.header)?;
  let (_, next, jump) = graph.test_pair(last)?;
  if (next, jump) != (done, restart) {
    return None;
  }

  let mut first = last;
  for _ in 0..MAX_GUARD_TERMS {
    let Some(previous) = first.checked_sub(2).filter(|&pc| pc >= span.header) else {
      break;
    };
    let Some((_, next, jump)) = graph.test_pair(previous) else {
      break;
    };
    if next != first || !(jump == restart || (next < jump && jump <= done)) {
      break;
    }
    first = previous;
  }
  Some(ClosingTests {
    first,
    last,
    done,
    restart,
    exit,
  })
}

fn repeat_exit(graph: &ControlFlowGraph, span: LoopSpan) -> Option<(BlockId, BlockId, RepeatExit)> {
  let latch = &graph.blocks[span.latch];
  let Some(base) = latch.close_before_jump else {
    return Some((span.continuation, span.header, RepeatExit::Direct));
  };
  let done = span.latch.checked_sub(1)?;
  let stop = &graph.blocks[done];
  (stop.close_before_jump == Some(base) && stop.successors == [Some(span.continuation), None])
    .then_some((
      done,
      span.latch,
      RepeatExit::Close {
        done: stop.words.start,
        restart: latch.words.start,
        latch: latch.terminator,
      },
    ))
}

fn closing_guard(
  graph: &ControlFlowGraph,
  first: BlockId,
  done: BlockId,
  restart: BlockId,
) -> Option<GuardExpr> {
  if restart > done
    && [done, restart].into_iter().any(|id| {
      graph.blocks[id]
        .predecessors
        .iter()
        .any(|pred| !(first..done).contains(pred))
    })
  {
    return None;
  }
  let mut reducer = GuardReducer::new();
  // Treat restarting as the shared false exit even when it jumps backwards.
  let false_exit = graph.blocks.len();
  for test in (first..done).step_by(2) {
    let (_, next, jump) = graph.test_pair(test)?;
    let block = &graph.blocks[test];
    if test != first
      && block
        .predecessors
        .iter()
        .any(|pred| !(first..test).contains(pred))
    {
      return None;
    }
    let target = if jump == restart { false_exit } else { jump };
    reducer.push(
      next,
      target,
      GuardExpr::Test {
        start: block.words.start,
        test: block.terminator,
      },
      GuardExpr::join,
    );
  }
  let (exit, condition) = reducer.reduced()?;
  (exit == false_exit).then(|| condition.clone())
}
