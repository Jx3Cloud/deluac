//! Recover constant-false clauses whose first jump the compiler bypassed.
use super::{BranchStep, LiftedTest};
use crate::bytecode::Op;
use crate::ir::lowering::{LowerRetainedRange, RegionBounds, RegionInput};
use crate::ir::{Condition, Expr, Lift, Stmt};
use crate::pass::Transform;
use crate::source::OptimizationLevel;

impl Lift<'_> {
  pub(super) fn lift_skipped_literal_elseif(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
  ) -> Option<(Stmt, usize)> {
    let otherwise = self.plain_jump_target(pc)?;
    if otherwise <= pc + 2 || otherwise >= bounds.end {
      return None;
    }
    let join = self.plain_jump_target(otherwise - 1)?;
    if join <= otherwise
      || join > bounds.end
      || self.cuts_loop(pc, join)
      || self.has_external_entry(pc, join)
    {
      return None;
    }
    self.try_lower(|lift| {
      let branch = lift.skipped_clauses(pc, otherwise, join, bounds)?;
      Some((branch, join))
    })
  }

  // In Lua 5.1.2, a failed test can jump straight past an entire
  // "elseif false" clause. The successful arm still jumps to the
  // common continuation just before the skipped clause's own jump.
  pub(super) fn skipped_after_test(
    &mut self,
    test: &LiftedTest,
    bounds: &RegionBounds,
  ) -> Option<BranchStep> {
    let start = test.fallthrough();
    let otherwise = test.jump;
    if self.optimization != OptimizationLevel::Roundtrip
      || !self.f.compiler.may_jump_on_true_literal
      || test.raw_jump != otherwise
      || otherwise <= start + 2
      || otherwise > bounds.end
    {
      return None;
    }
    let (stop, join) = (start..otherwise - 1).find_map(|pc| {
      self
        .skipped_clause_join(pc, otherwise, bounds)
        .map(|join| (pc, join))
    })?;
    if self.has_external_entry(test.first, join) || self.cuts_loop(test.first, join) {
      return None;
    }
    self.try_lower(|lift| {
      let yes = lift.region(start, stop, bounds.depth + 1, bounds.loop_exit)?;
      let no = lift.skipped_clauses(stop + 1, otherwise, join, bounds)?;
      Some(BranchStep::scoped(
        join,
        Stmt::If(test.predicate.clone(), yes, vec![no]),
      ))
    })
  }

  pub(in crate::ir) fn skipped_clause_join(
    &self,
    stop: usize,
    otherwise: usize,
    bounds: &RegionBounds,
  ) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip
      || !self.f.compiler.may_jump_on_true_literal
      || otherwise <= stop + 1
      || otherwise > bounds.end
      || self.f.code.get(stop)?.op != Op::Jmp
      || self.f.code.get(stop + 1)?.op != Op::Jmp
      || self.f.code.get(stop.checked_sub(1)?)?.op.is_test()
      || self.plain_jump_target(stop + 1) != Some(otherwise)
    {
      return None;
    }
    let join = self.plain_jump_target(stop)?;
    ((otherwise..=bounds.end).contains(&join)
      && (join == otherwise || self.plain_jump_target(otherwise - 1) == Some(join))
      && !self.has_external_entry(stop, otherwise))
    .then_some(join)
  }

  pub(in crate::ir) fn skipped_clauses(
    &mut self,
    pc: usize,
    otherwise: usize,
    join: usize,
    bounds: &RegionBounds,
  ) -> Option<Stmt> {
    // Lua threads each false test directly to the next live arm.
    // Only the final clause without an else can fall through.
    let mut heads = vec![pc];
    let mut head = pc + 2;
    while head < otherwise {
      if self.plain_jump_target(head) == Some(otherwise)
        && self.plain_jump_target(head - 1) == Some(join)
      {
        heads.push(head);
        // An empty arm still has a separate jump over the next clause.
        head += 2;
      } else {
        head += 1;
      }
    }
    if heads.len() < 2 && !self.f.compiler.may_jump_on_true_literal {
      return None;
    }
    // A jump to the next instruction can still mark an empty else.
    // Leave the final clause's own test intact when its body is empty.
    let empty_else = otherwise == join
      && heads.last().is_some_and(|&head| head + 1 < otherwise)
      && !self.f.code[otherwise - 2].op.is_test()
      && self.plain_jump_target(otherwise - 1) == Some(join);
    heads.push(otherwise);
    let depth = bounds.depth + 1;
    let loop_exit = bounds.loop_exit;
    // A final skipped arm has no live fallback. Its jump can mean
    // either "elseif false then work" or "elseif true then else work".
    // The second spelling uses a plain jump on both Lua 5.1 releases.
    let skipped_tail = otherwise == join;
    let mut arms = Vec::new();
    let mut tail = Vec::new();
    for pair in heads.windows(2) {
      let jumps = pair[1] != join || empty_else;
      let statements = LowerRetainedRange.apply(RegionInput {
        lift: self,
        start: pair[0] + 1,
        end: pair[1] - usize::from(jumps),
        depth,
        loop_exit,
      })?;
      if skipped_tail {
        arms.push((Condition::synthetic(Expr::Bool(true)), Vec::new()));
        if !jumps {
          tail = statements;
          break;
        }
      }
      arms.push((Condition::synthetic(Expr::Bool(skipped_tail)), statements));
    }
    if !skipped_tail {
      tail = self.else_region(otherwise, join, depth, loop_exit)?;
    } else if tail.is_empty() {
      tail.push(Stmt::Empty);
    }
    if arms.len() == 1 {
      let (test, yes) = arms.pop()?;
      return Some(Stmt::If(test, yes, tail));
    }
    Some(Stmt::ElseIf(arms, tail))
  }
}
