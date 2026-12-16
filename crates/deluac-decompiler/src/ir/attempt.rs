//! State owned by a single attempt to reconstruct a prototype.
use super::lowering::{FunctionOutput, LowerFunction};
use super::{IterationLabel, Lift};
use crate::bytecode::NormalizedPrototype;
use crate::pass::Transform;
use crate::registers::{range, Registers};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, PartialEq)]
pub(super) struct LabelPlan {
  pub targets: BTreeSet<usize>,
  // Only the last retry admits every standalone transfer. Some of its
  // jumps were threaded through an earlier goto by the compiler.
  pub transfers: Option<BTreeMap<usize, usize>>,
}

impl LabelPlan {
  pub fn new(targets: BTreeSet<usize>) -> Self {
    Self {
      targets,
      transfers: None,
    }
  }
}

#[derive(Clone, Copy)]
pub(super) enum FlowRecovery {
  Direct,
  ShareTails(usize),
  ThreadedLoops(usize),
}

#[derive(Default)]
pub(super) struct LoweringAttempt {
  pub possible_cells: Registers,
  pub graph_budget: Option<usize>,
  pub threaded_loops: bool,
  // Only populated on the pass that admits explicit jumps between blocks.
  pub labels: Option<LabelPlan>,
  // Compiler-reserved argument and iterator slots cannot be source locals.
  pub hidden_slots: Registers,
  pub iteration_labels: Vec<IterationLabel>,
  // Append during lowering. Only the chosen attempt needs a membership index.
  pub assignment_nils: Vec<usize>,
  pub entry_assignment_base: Option<usize>,
}

// A rejected arm may already have folded assignments. Restore their
// reservations together with the work budget, including on nested retries.
#[derive(Clone, Copy)]
pub(super) struct Checkpoint {
  graph_budget: Option<usize>,
  assignment_nils: usize,
  entry_assignment_base: Option<usize>,
}

impl LoweringAttempt {
  pub fn new(f: &NormalizedPrototype<'_>) -> Self {
    Self {
      hidden_slots: range(usize::from(f.signature.parameters), f.argument_slots()),
      ..Self::default()
    }
  }

  pub fn checkpoint(&self) -> Checkpoint {
    Checkpoint {
      graph_budget: self.graph_budget,
      assignment_nils: self.assignment_nils.len(),
      entry_assignment_base: self.entry_assignment_base,
    }
  }

  pub fn restore(&mut self, saved: Checkpoint) {
    self.graph_budget = saved.graph_budget;
    self.assignment_nils.truncate(saved.assignment_nils);
    self.entry_assignment_base = saved.entry_assignment_base;
  }
}

impl Lift<'_> {
  // Keep the decoded graph, its analysis and the lowering schedule.
  // Everything produced by an earlier reconstruction belongs to it alone.
  pub(super) fn lower_function(
    &mut self,
    possible_cells: Registers,
    recovery: FlowRecovery,
    labels: Option<LabelPlan>,
  ) -> Option<FunctionOutput> {
    self.attempt = LoweringAttempt {
      possible_cells,
      graph_budget: match recovery {
        FlowRecovery::Direct => None,
        FlowRecovery::ShareTails(n) | FlowRecovery::ThreadedLoops(n) => Some(n),
      },
      threaded_loops: matches!(recovery, FlowRecovery::ThreadedLoops(_)),
      labels,
      ..LoweringAttempt::new(self.f)
    };
    LowerFunction.apply(self)
  }

  pub(super) fn try_lower<T>(&mut self, lower: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
    let saved = self.attempt.checkpoint();
    let result = lower(self);
    if result.is_none() {
      self.attempt.restore(saved);
    }
    result
  }
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::*;
  use crate::func::Chunk;
  use crate::registers::slot;
  use crate::source::OptimizationLevel;
  use crate::TestResult;
  use deluac_vm::mlua::Lua;
  use std::rc::Rc;

  #[test]
  fn rejected_arms_restore_only_their_own_reservations() -> TestResult {
    let bytes = Lua::new().load("return").into_function()?.dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let mut lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    lift.attempt.graph_budget = Some(20);
    lift.attempt.assignment_nils.push(1);
    lift
      .try_lower(|lift| {
        lift.attempt.graph_budget = Some(15);
        lift.attempt.entry_assignment_base = Some(2);
        lift.attempt.assignment_nils.push(3);
        let rejected = lift.try_lower(|lift| {
          lift.attempt.graph_budget = Some(0);
          lift.attempt.entry_assignment_base = Some(4);
          lift.attempt.assignment_nils.extend([1, 5]);
          None::<()>
        });
        assert!(rejected.is_none());
        Some(())
      })
      .unwrap();
    assert_eq!(lift.attempt.graph_budget, Some(15));
    assert_eq!(lift.attempt.entry_assignment_base, Some(2));
    assert_eq!(lift.attempt.assignment_nils, [1, 3]);
    Ok(())
  }

  #[test]
  fn whole_function_retries_share_analysis_and_start_with_clean_state() -> TestResult {
    let bytes = Lua::new().load("return ...").into_function()?.dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let mut lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let hidden = lift.attempt.hidden_slots;
    lift
      .lower_function(
        Registers::EMPTY,
        FlowRecovery::ShareTails(30),
        Some(LabelPlan::default()),
      )
      .unwrap();
    let schedule = Rc::clone(lift.lowering.get().unwrap());
    lift
      .attempt
      .iteration_labels
      .push(IterationLabel::new(0, slot(1)));
    lift.attempt.hidden_slots = Registers::ALL;
    lift.attempt.assignment_nils.push(0);
    lift.attempt.entry_assignment_base = Some(0);

    lift
      .lower_function(slot(1), FlowRecovery::Direct, None)
      .unwrap();
    assert!(Rc::ptr_eq(lift.lowering.get().unwrap(), &schedule));
    assert_eq!(lift.attempt.possible_cells, slot(1));
    assert_eq!(lift.attempt.graph_budget, None);
    assert_eq!(lift.attempt.labels, None);
    assert_eq!(lift.attempt.hidden_slots, hidden);
    assert!(lift.attempt.iteration_labels.is_empty());
    assert!(lift.attempt.assignment_nils.is_empty());
    assert_eq!(lift.attempt.entry_assignment_base, None);
    Ok(())
  }
}
