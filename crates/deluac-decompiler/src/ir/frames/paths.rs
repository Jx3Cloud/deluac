//! Collect the first operand allocation reached on each forward path.

use super::Lift;
use crate::pass::Analyze;
use crate::registers::{slot, Registers};
use std::collections::BTreeSet;

pub(super) struct AnalyzeOperandFramePaths;

pub(super) enum FramePathStep {
  Follow,
  // A predicate and its jump are one decision in the path budget.
  Guard { jump: usize, skipped: usize },
  Allocate(usize),
  Exit,
}

impl<F> Analyze<(&Lift<'_>, &[usize], F)> for AnalyzeOperandFramePaths
where
  F: FnMut(usize) -> Option<FramePathStep>,
{
  type Facts = Option<Registers>;

  fn analyze(&self, (lift, entries, mut classify): (&Lift<'_>, &[usize], F)) -> Self::Facts {
    let mut pending: BTreeSet<_> = entries.iter().copied().collect();
    let mut bases = Registers::EMPTY;
    for _ in 0..64 {
      let Some(pc) = pending.pop_first() else {
        return Some(bases);
      };
      match classify(pc)? {
        FramePathStep::Follow => {
          let edges = lift.graph.at(pc)?.flow.successors.into_iter().flatten();
          for (next, _) in edges {
            if next <= pc {
              return None;
            }
            pending.insert(next);
          }
        }
        FramePathStep::Guard { jump, skipped } => {
          if jump <= pc || skipped <= pc {
            return None;
          }
          pending.extend([jump, skipped]);
        }
        FramePathStep::Allocate(base) => bases |= slot(base),
        FramePathStep::Exit => {}
      }
    }
    None
  }
}
