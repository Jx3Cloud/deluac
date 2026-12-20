//! An unpaired jump can close an empty branch. Lua 5.1.2 can also
//! use one for a literal operand within a short-circuit condition.
use super::{
  BranchElse, BranchInput, BranchRegion, Expr, Lift, LiftBranchRegion, Op, OptimizationLevel,
  RegionBounds,
};
use crate::ir::condition::InlinedTest;
use crate::ir::guards::raise_guard;
use crate::pass::{Plan, Transform};
use crate::structure::short_circuit::{GuardExpr, GuardReducer, ShortCircuit, MAX_GUARD_TERMS};

struct PlanJumpGuard {
  first: usize,
  end: usize,
}

struct JumpGuard {
  guard: GuardExpr,
  region: BranchRegion,
  ends_in_jump: bool,
}

// A TEST of a loaded false or nil is different from a bare jump.
// Its polarity matters on recompilation. Negating a literal folds it
// before the compiler emits the load.
fn loaded_test(lift: &Lift<'_>, test: usize) -> Option<bool> {
  let (Op::Test, source, _, c, _) = lift.ins(test)? else {
    return None;
  };
  let (Op::LoadBool | Op::LoadNil, dst, ..) = lift.ins(test.checked_sub(1)?)? else {
    return None;
  };
  (source == dst).then_some(c != 0)
}

fn inverts_literal(lift: &Lift<'_>, guard: &GuardExpr, invert: bool) -> bool {
  match guard {
    GuardExpr::Test { test, .. } => loaded_test(lift, *test).is_some_and(|sense| sense != invert),
    GuardExpr::Join(op, left, right) => {
      inverts_literal(lift, left, invert ^ (*op == ShortCircuit::Or))
        || inverts_literal(lift, right, invert)
    }
  }
}

struct Jump {
  pc: usize,
  target: usize,
}

impl Jump {
  // Lua 5.1 releases share a header. Prefer an empty then arm when
  // either compiler can reproduce the jumps with that spelling.
  fn empty_arm(&self, lift: &Lift<'_>, terms: &GuardReducer<GuardExpr>) -> Option<GuardExpr> {
    let Self { pc, target } = *self;
    // Once a readable test is complete, leave the following arm
    // separate. It may test a value observed by a later callback.
    if lift.retained_tests.is_some() && terms.reduced().is_some() {
      return None;
    }
    if target <= pc + 1 || !lift.ins(pc - 2)?.0.is_test() {
      return None;
    }
    // A conditional goto can have the same test and pair of jumps.
    // Respect the transfer and its scope boundary when we know one.
    if lift.f.code[pc].origin == crate::bytecode::WordOrigin::ReservedClose
      || lift.iteration_jump(pc, None).is_some()
    {
      return None;
    }
    // A second unpaired exit separates the two nonempty arms.
    if let Some(exit) = lift.plain_jump_target(target - 1) {
      if exit > target || exit == target && !lift.ins(target - 2)?.0.is_test() {
        return None;
      }
    }
    terms.before_jump(pc, target, GuardExpr::join)
  }

  // A jump over a break can give a one-pass repeat its only boundary.
  // In that case defer to the loop pass, even when the break is dead.
  fn crosses_break(&self, lift: &Lift<'_>) -> bool {
    (self.pc + 2..self.target).any(|pc| {
      lift.plain_jump_target(pc) == Some(self.target)
        && lift.plain_jump_target(pc - 1).is_some()
        && !lift.ins(pc - 2).is_some_and(|i| i.0.is_test())
    })
  }

  // Nested empty arms can all exit to the same join. A predecessor
  // entering the following clause must be kept separate.
  fn ends_clause(&self, lift: &Lift<'_>, first: usize) -> bool {
    let Self { pc, target } = *self;
    if lift.plain_jump_target(pc - 1) != Some(target)
      || lift
        .plain_jump_target(target - 1)
        .is_some_and(|exit| exit > target)
    {
      return false;
    }
    let mut after = pc + 1;
    while after < target && lift.plain_jump_target(after) == Some(target) {
      after += 1;
    }
    lift.has_edge(first..pc, after..after + 1)
  }
}

impl JumpGuard {
  fn checked(self, lift: &Lift<'_>, first: usize) -> Option<Self> {
    let end = self.region.continuation;
    (!lift.cuts_loop(first, end) && !lift.has_external_entry(first, end)).then_some(self)
  }
}

// A literal jump before a further test can belong to the guard
// itself. Check the two arms so a loop exit is never taken for an else.
fn shares_fallback(lift: &Lift<'_>, start: usize, exit: usize, end: usize) -> bool {
  start < exit
    && exit <= end
    && lift
      .plain_jump_target(exit - 1)
      .is_some_and(|join| join > exit && join <= end)
    && lift
      .next_guard_test(start, exit)
      .is_some_and(|test| lift.plain_jump_target(test + 1) == Some(exit))
}

impl Plan<&Lift<'_>> for PlanJumpGuard {
  type Output = Option<JumpGuard>;

  fn plan(&self, lift: &Lift<'_>) -> Self::Output {
    let Self { first, end } = *self;
    let readable = lift.retained_tests.is_some();
    if !readable && lift.optimization != OptimizationLevel::Roundtrip {
      return None;
    }

    let mut terms = GuardReducer::new();
    let mut jumps = 0;
    let mut needs_else = false;
    let mut loaded = false;
    let mut next = first;
    for _ in 0..MAX_GUARD_TERMS {
      // A leaf describes the truth value taking fallthrough. A bare
      // JMP never takes that edge, so it contributes false. In an OR
      // the reducer will invert the left operand as usual.
      let start = next;
      let bare = lift.ins(start)?.0 == Op::Jmp;
      let test = if start == first || bare {
        start
      } else {
        lift.next_guard_test(start, end)?
      };
      next = test + if bare { 1 } else { 2 };
      let target = lift.plain_jump_target(next - 1)?;
      if !(next..=end).contains(&target) {
        return None;
      }
      if bare && start == first {
        if !lift.f.compiler.may_jump_on_true_literal || target <= next {
          return None;
        }
        let right = lift.next_guard_test(next, end)?;
        if lift.plain_jump_target(right + 1) != Some(target) {
          return None;
        }
        terms.push(
          next,
          target,
          GuardExpr::Test { start, test },
          GuardExpr::join,
        );
        needs_else = true;
        jumps += 1;
        continue;
      }
      if bare {
        jumps += 1;
      } else if !readable {
        loaded |= loaded_test(lift, test).is_some();
      }

      // A jump over a LOADBOOL pair retains the destination in
      // expressions like `x = a == b and x`. Leave it to the value pass.
      if jumps != 0
        && target == next + 2
        && lift
          .graph
          .lift(next)
          .ok()?
          .boolean_load(false, true)
          .is_some()
      {
        return None;
      }
      if bare {
        let jump = Jump { pc: test, target };
        if let Some(guard) = jump.empty_arm(lift, &terms) {
          if loaded && inverts_literal(lift, &guard, false) || jump.crosses_break(lift) {
            return None;
          }
          return JumpGuard {
            guard,
            region: BranchRegion {
              then_arm: test..test,
              else_arm: Some(BranchElse::Lexical(next..target)),
              continuation: target,
              on_jump_copy: None,
            },
            ends_in_jump: false,
          }
          .checked(lift, first);
        }
        if !lift.f.compiler.may_jump_on_true_literal || !readable && jump.ends_clause(lift, first) {
          return None;
        }
      }
      // A loaded literal is evidence for the compiler that keeps
      // literal tests. Do not introduce additional loads on that path.
      if loaded && jumps != 0 {
        return None;
      }

      terms.push(
        next,
        target,
        GuardExpr::Test { start, test },
        GuardExpr::join,
      );
      if jumps == 0 {
        continue;
      }
      let Some((_, guard)) = terms.reduced() else {
        continue;
      };
      let reaches_body = !bare || lift.has_edge(first..test, next..next + 1);
      // In (a or true or false) and b, the literal after the
      // reduced pair still shares b's failure destination.
      if bare
        && (target == next + 1
          && lift
            .plain_jump_target(next)
            .is_some_and(|exit| shares_fallback(lift, target, exit, end))
          || !reaches_body && !readable && shares_fallback(lift, next, target, end))
      {
        continue;
      }
      if (!bare || !reaches_body)
        && target > next + 1
        && lift.plain_jump_target(next) == Some(target)
      {
        needs_else |= !readable && !reaches_body;
        continue;
      }
      // In `(x or false) and y` the next operand can still share the
      // same failure target after the first two terms reduce.
      if reaches_body
        && lift
          .next_guard_test(next, target)
          .is_some_and(|at| lift.plain_jump_target(at + 1) == Some(target))
      {
        continue;
      }
      if lift
        .plain_jump_target(first)
        .is_some_and(|dest| dest != target)
      {
        return None;
      }
      let mut region = BranchRegion {
        then_arm: next..target,
        else_arm: None,
        continuation: target,
        on_jump_copy: None,
      };
      if let Some(exit) = lift.plain_jump_target(target - 1).filter(|_| target > next) {
        // A paired jump belongs to another test, not an else.
        if lift.ins(target - 2)?.0.is_test() {
          needs_else |= !readable && !reaches_body && jumps == 1;
          continue;
        }
        if exit <= target || exit > end {
          continue;
        }
        region.then_arm.end -= 1;
        region.else_arm = Some(BranchElse::Lexical(target..exit));
        region.continuation = exit;
      }
      // A closing jump followed by another test with the same
      // destination can be an elseif on either Lua 5.1 compiler.
      if needs_else && region.else_arm.is_none() {
        return None;
      }
      // A single closing jump can also select the false load of
      // a boolean result. The skipped arm is then an operand.
      let boolean_tail = region.continuation == target + 2
        && matches!(lift.ins(target), Some((Op::LoadBool, _, 0, 1, _)));
      if bare
        && (jumps == 1 && region.else_arm.is_none()
          || readable && target == next
          || !reaches_body && jumps == 1 && (readable || boolean_tail))
      {
        return None;
      }
      return JumpGuard {
        guard: guard.clone(),
        region,
        ends_in_jump: bare,
      }
      .checked(lift, first);
    }
    None
  }
}

impl Lift<'_> {
  // In "true or condition" the first jump skips the whole guard.
  // The remaining tests can still determine the caller's stack size.
  pub(super) fn skipped_condition(
    &mut self,
    first: usize,
    body: usize,
    join: usize,
    depth: usize,
  ) -> Option<crate::ir::Condition> {
    use crate::ir::guards::join_predicates;
    let mut terms = GuardReducer::new();
    let mut following = Vec::new();
    let mut start = first + 1;
    for _ in 0..MAX_GUARD_TERMS {
      let test = self.next_guard_test(start, body)?;
      let next = test + 2;
      let target = self.plain_jump_target(test + 1)?;
      if next > body || target <= next || target > body && target != join {
        return None;
      }
      let (value, written) = self.inline_guard_operand(start, test, depth)?;
      terms.push(next, target, value, join_predicates);
      following.push(InlinedTest::new(start..test, written));
      if next == body {
        let (_, right) = terms.reduced()?;
        let expr = crate::ir::binary("or", Expr::Bool(true), right.clone());
        let mut condition = self.condition_with_terms(first, expr, following);
        if self.retained_tests.is_some() {
          condition.retain_frame();
        }
        return Some(condition);
      }
      start = next;
    }
    None
  }

  pub(super) fn lift_jump_guard(
    &mut self,
    first: usize,
    bounds: &RegionBounds,
  ) -> Option<(super::Stmt, usize)> {
    let plan = PlanJumpGuard {
      first,
      end: bounds.end,
    }
    .plan(self)?;
    self.try_lower(|lift| {
      let mut following = Vec::new();
      let expr = raise_guard(&plan.guard, &mut |start, test| {
        if lift.ins(test)?.0 == Op::Jmp {
          return Some(Expr::Bool(false));
        }
        if test == first {
          return lift.branch_predicate(first);
        }
        let (expr, written) = lift.inline_guard_operand(start, test, bounds.depth)?;
        following.push(InlinedTest::new(start..test, written));
        Some(expr)
      })?;
      let mut condition = lift.condition_with_terms(first, expr, following);
      // A skipped operand can still locate the first temporary.
      // Inputs below it must stay in their original local slots.
      let other_base = || {
        let BranchElse::Lexical(other) = plan.region.else_arm.as_ref()? else {
          return None;
        };
        let first = plan.region.then_arm.start;
        let base = lift.graph.value_destination(other.start)?;
        (matches!(lift.ins(first)?, (Op::Return, ..))
          || lift.graph.value_destination(first) == Some(base))
        .then_some(base)
      };
      if let Some(base) = condition.temporary_base().or_else(other_base) {
        crate::ir::guards::reserve_condition_inputs(&mut condition.expr, base);
      }
      if plan.ends_in_jump {
        condition.mark_jump_literal(lift);
        if let Some(BranchElse::Lexical(other)) = &plan.region.else_arm {
          if let Some(branch) = lift.skipped_after_test(
            first,
            &condition,
            plan.region.then_arm.start,
            other.start,
            bounds,
          ) {
            return Some(branch);
          }
        }
      }
      let (stmt, end) = LiftBranchRegion.apply(BranchInput {
        condition,
        lift,
        region: plan.region,
        depth: bounds.depth + 1,
        loop_exit: bounds.loop_exit,
        retain_copy_source: false,
      })?;
      Some((stmt, end))
    })
  }
}
