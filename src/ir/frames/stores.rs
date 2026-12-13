//! Separate plain store runs from stores consuming a staged operand frame.

use crate::bytecode::{Operand, Operation, RegisterValue};
use crate::ir::Lift;
use crate::pass::Analyze;
use crate::registers::{range, slot, Registers};
use crate::source::OptimizationLevel;
use crate::structure::AnalyzeValueRegion;
use std::collections::HashMap;
use std::ops::Range;

pub(in crate::ir) struct AnalyzeStoreRun {
  pub end: usize,
}

#[derive(Clone, Copy)]
pub(in crate::ir) struct StoreRun {
  pub next: usize,
  pub reads: Registers,
}

impl StoreRun {
  fn empty(next: usize) -> Self {
    Self {
      next,
      reads: Registers::EMPTY,
    }
  }
}

// Assignment recovery asks about the suffix after each store. Compute
// overlapping suffixes once, including runs longer than a register frame.
pub(in crate::ir) struct StoreRuns(HashMap<usize, StoreRun>);

impl StoreRuns {
  fn new(lift: &Lift<'_>) -> Self {
    let mut runs = HashMap::new();
    for (pc, step) in lift.graph.iter().rev() {
      if let Operation::Store(_) = step.operation {
        let mut run = runs
          .get(&step.end)
          .copied()
          .unwrap_or_else(|| StoreRun::empty(step.end));
        run.reads |= step.flow.reads;
        runs.insert(pc, run);
      }
    }
    Self(runs)
  }
}

impl Analyze<(&Lift<'_>, usize)> for AnalyzeStoreRun {
  type Facts = StoreRun;

  fn analyze(&self, (lift, start): (&Lift<'_>, usize)) -> StoreRun {
    let mut prefix = StoreRun::empty(start);
    if start >= self.end
      || !matches!(
        lift.graph.at(start).map(|step| step.operation),
        Some(Operation::Store(_))
      )
    {
      return prefix;
    }
    let runs = lift.store_runs.get_or_init(|| StoreRuns::new(lift));
    let run = runs.0[&start];
    if run.next <= self.end {
      return run;
    }
    // A branch or a nested region can end inside the physical run.
    for pc in start..self.end {
      let Some(step) = lift.graph.at(pc) else { break };
      let Operation::Store(_) = step.operation else {
        break;
      };
      prefix.reads |= step.flow.reads;
      prefix.next = step.end;
    }
    prefix
  }
}

impl Lift<'_> {
  pub(in crate::ir) fn staged_at(&self, pc: usize) -> Option<StagedStore> {
    staged_store(self.graph.at(pc)?.operation)
  }
}

pub(in crate::ir) struct StagedStore {
  pub source: usize,
  pub target_reads: Registers,
}

pub(in crate::ir) fn staged_store(operation: Operation<'_>) -> Option<StagedStore> {
  let (source, target_reads) = match operation {
    Operation::Load {
      destination,
      value: RegisterValue::Copy(source),
    } if destination < source => (source, Registers::EMPTY),
    Operation::Store(store) => {
      let Operand::Register(source) = store.value() else {
        return None;
      };
      (source, store.target_reads())
    }
    _ => return None,
  };
  (target_reads & !Registers::below(source) == Registers::EMPTY).then_some(StagedStore {
    source,
    target_reads,
  })
}

// Follow an RHS result to its store. Later expressions allocate above it.
// Lua then stores from the top down, possibly writing the last expression
// directly to its destination before consuming the staged registers.
pub(in crate::ir) struct AnalyzeStagedResult {
  pub result: usize,
  pub end: usize,
}

struct PreparedStores {
  // The first store and the first store that pops a staged operand.
  first: usize,
  staged: usize,
  prepared: Registers,
  direct_reads: Registers,
}

impl AnalyzeStagedResult {
  fn prepare(&self, lift: &Lift<'_>, start: usize) -> Option<PreparedStores> {
    let Self { result, end } = *self;
    let above = !Registers::below(result + 1);
    let mut prepared = Registers::EMPTY;
    let mut pc = start;
    while pc < end {
      let step = lift.graph.at(pc)?;
      let reads = step.flow.reads;
      if step.end > end {
        return None;
      }
      let direct = match step.operation {
        Operation::Store(_) if reads & !Registers::below(result) == Registers::EMPTY => {
          Some(step.end)
        }
        // A conditional copy can leave the old value of a lower local
        // in place on one edge. Its jump must rejoin immediately.
        Operation::TestSet(test)
          if test.copy.destination < result
            && lift.test_set_for_lift(pc).is_some()
            && lift.plain_jump_target(step.end) == Some(step.end + 1) =>
        {
          Some(step.end + 1)
        }
        _ if step.value_destination().is_some_and(|dst| dst < result)
          && staged_store(step.operation).is_none_or(|store| store.source < result) =>
        {
          Some(step.end)
        }
        _ => None,
      };
      if let Some(staged) = direct {
        return Some(PreparedStores {
          first: pc,
          staged,
          prepared,
          direct_reads: reads,
        });
      }
      if staged_store(step.operation).is_some_and(|store| store.source >= result) {
        return Some(PreparedStores {
          first: pc,
          staged: pc,
          prepared,
          direct_reads: Registers::EMPTY,
        });
      }
      if reads.contains(result) {
        return None;
      }
      if matches!(step.operation, Operation::Test(_))
        && lift.plain_jump_target(step.end) == Some(step.end + 1)
      {
        // A discarded test has no copy edge. Both paths prepare the
        // same following operand.
        pc = step.end + 1;
      } else if let Some(writes) = step.fallthrough_writes() {
        if writes == Registers::EMPTY || writes & !above != Registers::EMPTY {
          return None;
        }
        prepared |= writes;
        pc = step.end;
      } else {
        // Only a value with a known join can cross a branch. Its
        // scratch slots are not guaranteed to survive on both paths.
        let region = AnalyzeValueRegion::new(&lift.graph, lift.blocks.as_ref()).analyze(pc..end)?;
        if region.result == result || region.continuation <= pc {
          return None;
        }
        let mut inputs = Registers::EMPTY;
        for part in lift.graph.lift_block(pc..region.continuation) {
          let part = lift.graph.at(part.ok()?.pc)?;
          inputs |= part.flow.reads;
          if part.flow.reads.contains(result)
            || part.possible_writes() & !(above | slot(region.result)) != Registers::EMPTY
          {
            return None;
          }
        }
        if region.result < result {
          return Some(PreparedStores {
            first: pc,
            staged: region.continuation,
            prepared,
            direct_reads: inputs,
          });
        }
        prepared |= slot(region.result);
        pc = region.continuation;
      }
    }
    None
  }
}

impl Analyze<(&Lift<'_>, usize)> for AnalyzeStagedResult {
  type Facts = Option<Range<usize>>;

  fn analyze(&self, (lift, start): (&Lift<'_>, usize)) -> Self::Facts {
    let Self { result, end } = *self;
    if start >= end
      || lift.captured_at(start).contains(result)
      || !lift.live_at(start).contains(result)
    {
      return None;
    }
    let PreparedStores {
      first,
      staged,
      prepared,
      direct_reads,
    } = self.prepare(lift, start)?;
    let top = lift.staged_at(staged)?.source;
    if top < result
      || range(result + 1, top + 1) & !prepared != Registers::EMPTY
      || direct_reads & range(result, top + 1) != Registers::EMPTY
      || direct_reads & !Registers::below(result) & !prepared != Registers::EMPTY
    {
      return None;
    }
    // Every store consumes exactly one register. A lower address can
    // outlive the write but each staged source must die at its store.
    let mut pc = staged;
    for expected in (result..=top).rev() {
      let step = lift.graph.at(pc)?;
      let store = staged_store(step.operation)?;
      if step.end > end
        || store.source != expected
        || store.target_reads & !Registers::below(result) != Registers::EMPTY
        || (lift.captured_at(pc) | lift.live_at(step.end)).contains(expected)
      {
        return None;
      }
      pc = step.end;
    }
    let discarded_test = first > start && lift.plain_jump_target(first - 1) == Some(first);
    let earlier = lift.continues_assignment(pc - 1, pc, end);
    if !earlier {
      if lift.optimization != OptimizationLevel::Roundtrip {
        return None;
      }
      // Even a lone store can have a previous operand. A saved address
      // below its source identifies the conflict before the choice.
      if first == staged && result == top && !discarded_test {
        let address = result.checked_sub(1)?;
        if !lift.staged_at(first)?.target_reads.contains(address) {
          return None;
        }
        lift.saved_address(first, pc, address)?;
      }
    }
    if lift.has_external_entry(start, pc) {
      return None;
    }
    Some(first..pc)
  }
}
