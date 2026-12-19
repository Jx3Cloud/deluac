//! Connect staged results and prepared destinations to the allocation on exit.

use super::{AssignmentFrame, AssignmentRewrite, PlanParallelAssignment};
use crate::bytecode::Operation;
use crate::ir::frames::{staged_store, AnalyzeReusedOperandFrame};
use crate::ir::origins::StatementOrigins;
use crate::ir::{Lift, LocalScopeEnd, Stmt};
use crate::pass::{Analyze, Plan};
use crate::registers::{range, Registers};
use std::ops::Range;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(crate) enum AssignmentWindowRecovery {
  Disabled,
  StagedResults,
  #[default]
  PreparedOperands,
}

pub(super) struct AnalyzeAssignmentOperandWindow;

pub(super) struct AssignmentOperandWindow {
  last_store: usize,
  continuation: usize,
  staged_results: Range<usize>,
  target_reads: Registers,
}

impl Analyze<(&Lift<'_>, usize, usize)> for AnalyzeAssignmentOperandWindow {
  type Facts = Option<AssignmentOperandWindow>;

  fn analyze(&self, (lift, pc, next): (&Lift<'_>, usize, usize)) -> Self::Facts {
    let rhs_base = lift.staged_at(pc)?.source;
    let mut top = rhs_base;
    let mut target_reads = Registers::EMPTY;
    for instruction in (0..=pc).rev().map_while(|at| lift.graph.at(at)) {
      if let Some(store) = staged_store(instruction.operation).filter(|store| store.source == top) {
        top += 1;
        target_reads |= store.target_reads;
        continue;
      }
      // A direct final store can use a prepared receiver or key too.
      if let Operation::Store(store) = instruction.operation {
        target_reads |= store.target_reads();
      }
      break;
    }
    Some(AssignmentOperandWindow {
      last_store: pc,
      continuation: next,
      staged_results: rhs_base..top,
      target_reads,
    })
  }
}

pub(super) struct PlanAssignmentOperandWindow<'lift, 'code> {
  pub lift: &'lift Lift<'code>,
  pub end: usize,
  pub reused_base: Option<usize>,
}

impl Plan<(&[Stmt], &StatementOrigins, AssignmentOperandWindow)>
  for PlanAssignmentOperandWindow<'_, '_>
{
  type Output = Option<AssignmentRewrite>;

  fn plan(
    &self,
    (body, origins, window): (&[Stmt], &StatementOrigins, AssignmentOperandWindow),
  ) -> Self::Output {
    let Self {
      lift,
      end,
      reused_base,
    } = *self;
    let include_prepared =
      lift.options.assignment_windows == AssignmentWindowRecovery::PreparedOperands;
    let staged = window.staged_results.len();
    if staged < 2 && !include_prepared {
      return None;
    }
    let rhs_base = window.staged_results.start;
    // Reusing a lone source above the address shows that the
    // receiver or key remained a local. Do not widen a rejected
    // store into a parallel assignment below that boundary.
    if staged == 1 && reused_base == Some(rhs_base) {
      return None;
    }
    // Only slots observed in the LHS can extend the window below the
    // staged results. The assignment planner verifies their producers.
    let prepared = if include_prepared {
      (0..rhs_base)
        .rev()
        .take_while(|&slot| window.target_reads.contains(slot))
        .count()
    } else {
      0
    };
    // A following allocation can reclaim the whole address frame. A
    // lower write outside this window may just update a separate local.
    let upper = reused_base
      .filter(|&base| (rhs_base - prepared..rhs_base).contains(&base))
      .filter(|&base| {
        (AnalyzeReusedOperandFrame { base, end }).analyze((lift, window.continuation))
      })
      .unwrap_or(rhs_base);
    for base in (rhs_base - prepared..=upper).rev() {
      let reused = (AnalyzeReusedOperandFrame { base, end }).analyze((lift, window.continuation));
      if !reused && base == rhs_base {
        continue;
      }
      let plan = PlanParallelAssignment {
        lift,
        frame: AssignmentFrame { base, reused },
        pc: window.last_store,
        next: window.continuation,
      };
      let Some(rewrite) = plan.plan((body, origins)) else {
        continue;
      };
      let complete = match &rewrite.statement {
        Stmt::Set(targets, _) => {
          targets.len() == staged || include_prepared && targets.len() == staged + 1
        }
        Stmt::Locals(slots, _, LocalScopeEnd::BeforeReuse) if staged > 1 && base == rhs_base => {
          *slots == range(base, base + staged)
        }
        _ => false,
      };
      if complete {
        return Some(rewrite);
      }
    }
    None
  }
}
