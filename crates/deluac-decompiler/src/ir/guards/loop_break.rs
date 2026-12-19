//! Group short-circuit tests whose fallthrough ends in `break`.

use super::super::lowering::RegionBounds;
use super::{Lift, Stmt};
use crate::bytecode::Op;
use crate::pass::{Analyze, Plan};
use crate::registers::Registers;

pub(in crate::ir) struct PlanLoopBreakGuard<'a> {
  pub first: usize,
  pub bounds: &'a RegionBounds,
  pub prefix: &'a [Stmt],
}

struct BreakEdges {
  last_test: usize,
  else_end: Option<usize>,
  break_jump: usize,
  continuation: usize,
  exit: usize,
  threaded_head: Option<usize>,
}

struct AnalyzeBreakEdges;

impl Analyze<(&Lift<'_>, &PlanLoopBreakGuard<'_>)> for AnalyzeBreakEdges {
  type Facts = Option<BreakEdges>;

  fn analyze(&self, (lift, plan): (&Lift<'_>, &PlanLoopBreakGuard<'_>)) -> Self::Facts {
    let PlanLoopBreakGuard {
      first,
      bounds,
      prefix,
    } = *plan;
    let exit = bounds.loop_exit?;
    // In 'if a then if b then break end ... goto label end break',
    // a failed test of a is threaded to the final break. Combining a
    // and b would lose the jump following the goto.
    if bounds.end >= first + 4
      && lift.f.code[bounds.end - 1].origin == crate::bytecode::WordOrigin::ReservedClose
      && lift.plain_jump_target(bounds.end - 1) == Some(exit)
      && lift.f.code[bounds.end - 2].origin == crate::bytecode::WordOrigin::ReservedClose
      && lift.plain_jump_target(bounds.end - 2) != Some(exit)
    {
      return None;
    }
    // In (a and b) or c the first jump can lead to c. Require a
    // short-circuit edge to the loop exit before the final break.
    let target = bounds.target(lift.target(first + 1)?);
    let exit = if target > bounds.end && lift.active_iteration_label(target).is_some() {
      target
    } else {
      exit
    };
    if target != exit && (target <= first + 2 || target >= bounds.end) {
      return None;
    }

    let head = bounds.start;
    // A while header can share its exit with a later body break. If the
    // prefix updates a loop-carried register or defines a local still
    // needed after the test, it already belongs to the body.
    // A guard consumes a single result. A multi-result assignment
    // before the test also places the guard inside the loop body.
    let probing_while_head = lift
      .loop_headers()
      .get(&head)
      .is_some_and(|&latch| lift.unconditional_back_edge(latch) == Some(head))
      && prefix.iter().all(|stmt| match stmt {
        Stmt::Set(to, _) => to.len() == 1,
        Stmt::Call { .. } => true,
        _ => false,
      })
      && !writes_loop_local(lift, head, first);
    if probing_while_head {
      return None;
    }

    let mut exits_early = false;
    let mut test = first;
    for _ in 1..24 {
      let break_jump = test + 2;
      let continuation = break_jump + 1;
      let raw_jump = lift.target(test + 1)?;
      if lift.crosses_loop_header(first, break_jump) {
        return None;
      }
      // A plain latch can be bypassed by the test's continuing edge.
      // Both edges restart at the same instruction without modifying registers.
      let threaded_head = (continuation == bounds.end && continuation + 1 == exit)
        .then(|| lift.unconditional_back_edge(continuation))
        .flatten()
        .filter(|&head| head == raw_jump && head <= first);
      // An else arm leaves a second jump after the break. It is
      // threaded straight to the loop head when the arm ends the body.
      let else_end = (raw_jump == continuation + 1)
        .then(|| {
          let join = lift.plain_jump_target(continuation)?;
          // An elseif may start well after the loop header.
          if bounds.end + 1 == exit && lift.unconditional_back_edge(bounds.end) == Some(join) {
            Some(bounds.end)
          } else if join > raw_jump
            && join <= bounds.end
            // A separate break is followed by the jump over its else
            // arm. A direct branch needs an explicit close as evidence.
            && (lift.f.compiler.breaks == crate::dialect::BreakMode::SeparateJump
              || lift.f.code[break_jump].origin == crate::bytecode::WordOrigin::ReservedClose)
          {
            Some(join)
          } else {
            None
          }
        })
        .flatten();
      let (continuation, else_end) =
        if let Some(join) = lift.skipped_clause_join(continuation, raw_jump, bounds) {
          (raw_jump, Some(join))
        } else {
          (continuation + usize::from(else_end.is_some()), else_end)
        };
      let skips_break = bounds.target(raw_jump) == continuation;
      if exits_early
        && (skips_break || threaded_head.is_some())
        && continuation <= bounds.end
        && matches!(lift.ins(break_jump), Some((Op::Jmp, ..)))
        && bounds.target(lift.target(break_jump)?) == exit
        && !lift.has_external_entry(first, else_end.unwrap_or(continuation))
      {
        return Some(BreakEdges {
          last_test: test,
          else_end,
          break_jump,
          continuation,
          exit,
          threaded_head,
        });
      }
      exits_early |= bounds.target(raw_jump) == exit;
      test = lift.next_guard_test(break_jump, bounds.end)?;
    }
    None
  }
}

fn writes_loop_local(lift: &Lift<'_>, head: usize, first_test: usize) -> bool {
  let needed = lift.live_at(head) | lift.live_at(first_test + 2);
  (head..first_test)
    .filter_map(|pc| lift.graph.at(pc))
    .flat_map(|instruction| instruction.flow.successors.into_iter().flatten())
    .any(|(_, writes)| writes & needed != Registers::EMPTY)
}

impl Plan<&mut Lift<'_>> for PlanLoopBreakGuard<'_> {
  type Output = Option<(usize, Stmt)>;

  fn plan(&self, lift: &mut Lift<'_>) -> Self::Output {
    let edges = AnalyzeBreakEdges.analyze((&*lift, self))?;
    let initial = lift.branch_predicate(self.first)?;
    let saved = lift.attempt.checkpoint();
    let condition = lift.join_guard_terms(
      self.first,
      edges.break_jump,
      initial,
      |raw_target| {
        let target = self.bounds.target(raw_target);
        if target == edges.exit {
          edges.break_jump
        } else if Some(raw_target) == edges.threaded_head {
          edges.continuation
        } else {
          target
        }
      },
      edges.continuation,
      |lift, start, test| lift.inline_guard_operand(start, test, self.bounds.depth),
    );
    if let Some((_, condition)) = condition.filter(|(last, _)| *last == edges.last_test) {
      let (join, otherwise) = if let Some(end) = edges.else_end {
        let arm = if edges.break_jump + 2 < edges.continuation {
          lift
            .skipped_clauses(edges.break_jump + 2, edges.continuation, end, self.bounds)
            .map(|stmt| vec![stmt])
        } else {
          lift.region(
            edges.continuation,
            end,
            self.bounds.depth + 1,
            self.bounds.loop_exit,
          )
        };
        let Some(arm) = arm else {
          lift.attempt.restore(saved);
          return None;
        };
        (end, arm)
      } else {
        (edges.continuation, Vec::new())
      };
      let transfer = if self.bounds.loop_exit == Some(edges.exit) {
        Stmt::Break
      } else {
        lift
          .active_iteration_label(edges.exit)?
          .transfer(lift.jump_site(edges.break_jump))
      };
      return Some((join, Stmt::If(condition, vec![transfer], otherwise)));
    }
    lift.attempt.restore(saved);
    None
  }
}
