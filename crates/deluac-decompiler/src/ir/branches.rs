//! Lift verified branch boundaries while preserving lexical arm scopes.
mod jump_guard;
mod literal_return;
mod rejoined;

use super::guards::loop_break::PlanLoopBreakGuard;
use super::lowering::{LowerRegion, LowerRetainedRange, RegionBounds, RegionInput, RegionOutput};
use super::value_group::{
  AnalyzeTestSetBinding, LiftValueGroup, LiftedValueGroup, PlanValueGroup, ValueGroupInput,
};
use super::{
  binary, has_free_break, negate, retained_repeat_test_base, Condition, Expr, Lift, Stmt, UnaryOp,
};
use crate::bytecode::{BlockInstruction, Comparison, Op, Operation, RegisterCopy, Test, TestSet};
use crate::dialect::{BreakMode, CloseMode, GotoMode};
use crate::func::Constant;
use crate::pass::{Analyze, Plan, Transform};
use crate::registers::Registers;
use crate::source::OptimizationLevel;
use crate::structure::{AnalyzeBranchRegion, AnalyzeValueRegion, BranchElse, BranchRegion};
use std::collections::BTreeMap;
use std::ops::RangeInclusive;

pub(super) struct BranchStep {
  pub continuation: usize,
  pub output: BranchOutput,
}

pub(super) enum BranchOutput {
  Statement(Stmt),
  Scoped(Stmt),
  OperandValue(Stmt),
  GroupedValue(LiftedValueGroup),
  Pair([Stmt; 2]),
}

pub(super) enum JumpStep {
  End,
  Forward(usize),
  Goto(Stmt),
  Arm {
    statement: Stmt,
    continuation: usize,
  },
  Break,
}

impl BranchStep {
  fn plain(continuation: usize, statement: Stmt) -> Self {
    Self {
      continuation,
      output: BranchOutput::Statement(statement),
    }
  }

  fn scoped(continuation: usize, statement: Stmt) -> Self {
    Self {
      continuation,
      output: BranchOutput::Scoped(statement),
    }
  }

  pub(super) fn value(continuation: usize, statement: Stmt) -> Self {
    Self {
      continuation,
      output: BranchOutput::OperandValue(statement),
    }
  }

  pub(super) fn pair(continuation: usize, statements: [Stmt; 2]) -> Self {
    Self {
      continuation,
      output: BranchOutput::Pair(statements),
    }
  }
}

struct LiftedTest {
  first: usize,
  last: usize,
  raw_jump: usize,
  jump: usize,
  predicate: Condition,
}

impl LiftedTest {
  fn fallthrough(&self) -> usize {
    self.last + 2
  }

  fn is_single(&self) -> bool {
    self.first == self.last
  }
}

impl Lift<'_> {
  // In 5.2 and 5.3 the test itself branches to the label and
  // the following instruction skips the arm. A reserved jump in
  // 5.5 goes to the label after the test has skipped the arm.
  pub(super) fn skipped_arm(&self, pc: usize) -> Option<(usize, usize)> {
    let (taken, other) = self.blocks.as_ref()?.skipped_arm_targets(pc)?;
    match self.f.compiler.gotos {
      GotoMode::DirectBranch if taken < other => Some((taken, other)),
      GotoMode::ReservedClose
        if other < taken
          && self.f.code[pc].origin == crate::bytecode::WordOrigin::ReservedClose =>
      {
        Some((other, taken))
      }
      _ => None,
    }
  }

  fn is_shared_close(&self, pc: usize) -> bool {
    self.f.code[pc].origin == crate::bytecode::WordOrigin::ClosingJump { shared: true }
  }

  pub(super) fn skips_capture(&self, pc: usize, target: usize) -> bool {
    let transfer = match self.f.compiler.gotos {
      GotoMode::SeparateJump => pc > 0 && !self.f.code[pc - 1].op.is_test(),
      GotoMode::ReservedClose => self.transfer_close(pc).is_some(),
      GotoMode::DirectBranch => {
        self.is_shared_close(pc) && (pc == 0 || self.f.code[pc - 1].op != Op::Jmp)
      }
      GotoMode::Unsupported => false,
    };
    if !transfer || target <= pc + 1 {
      return false;
    }
    let Some((Op::Close, mut base, ..)) = self.ins(target) else {
      return false;
    };
    // A terminal label can close nested blocks consecutively. A jump
    // over both declarations skips bindings down to the lowest CLOSE.
    let mut next = target + 1;
    while let Some((Op::Close, first, ..)) = self.ins(next) {
      base = base.min(first);
      next += 1;
    }
    let existing = self.captured_at(pc) | self.live_at(pc + 1) | Registers::below(base);
    let skipped = self.captured_at(target) & !existing;
    match self.transfer_close(target) {
      Some(inner) => skipped & Registers::below(inner) != Registers::EMPTY,
      None => skipped != Registers::EMPTY,
    }
  }

  pub(super) fn transfer_target(&self, pc: usize) -> Option<usize> {
    if self.is_shared_close(pc) {
      self.target(pc)
    } else {
      self.plain_jump_target(pc)
    }
  }

  fn iteration_jump(&self, pc: usize, loop_exit: Option<usize>) -> Option<Stmt> {
    if self.attempt.iteration_labels.is_empty() && self.attempt.labels.is_none() {
      return None;
    }
    let transfers = self.explicit_transfers();
    let target = transfers
      .and_then(|m| m.get(&pc).copied())
      .or_else(|| self.transfer_target(pc))?;
    let marked = self.f.code[pc].origin == crate::bytecode::WordOrigin::ReservedClose;
    // A test in Lua 5.4 can branch straight to a break. A Lua 5.5
    // break can also share a terminal label, but only a goto there
    // closes from slot zero when the loop starts above it.
    let shared_break = Some(target) == loop_exit
      && match self.f.compiler.gotos {
        GotoMode::SeparateJump => pc > 0 && self.f.code[pc - 1].op.is_test(),
        GotoMode::ReservedClose => {
          target + 1 == self.f.code.len()
            && (marked || self.transfer_close(pc).is_some_and(|base| base > 0))
        }
        _ => false,
      };
    // A jump immediately following another jump normally skips the
    // else arm. The first can instead skip an explicit transfer, or
    // the second can jump over a block with its own entry label.
    if !shared_break
      && self.has_label(target)
      && (target < pc
        || marked
        || self.transfer_close(pc).is_some()
        || self.f.compiler.gotos.can_omit_close()
          && (pc == 0
            || self.f.code[pc - 1].op != Op::Jmp
            || self.plain_jump_target(pc - 1) == Some(pc + 1)
            || self.threaded_exit_test(pc).is_some()
            || self.threaded_exit_test(pc + 1).is_some()
            || self.has_label(pc + 1)
            || self.skipped_arm(pc).is_some()
            || transfers.is_some()))
    {
      return Some(Stmt::Goto {
        label: target,
        live: self.live_on_entry(target, self.captured_at(pc)) & !self.attempt.hidden_slots,
        site: self.jump_site(pc),
      });
    }
    let label = self.active_iteration_label(target)?;
    let site = self.jump_site(pc);
    if site.scope.is_some() || self.skips_capture(pc, target) {
      return Some(label.transfer(site));
    }
    if self.f.compiler.gotos == GotoMode::SeparateJump
      && target > pc + 1
      && self.transfer_close(target).is_some()
      && pc > 0
      && self.f.code[pc - 1].op != Op::Close
    {
      return None;
    }
    // A nested loop's break and a goto in its body can share an exit.
    // In Lua 5.4 only the goto has a separate jump after the test.
    let guarded_goto = self.f.compiler.gotos == GotoMode::SeparateJump
      && pc > 0
      && self.plain_jump_target(pc - 1) == Some(pc + 1);
    if !guarded_goto && loop_exit.is_some_and(|exit| self.exit_targets(exit).contains(&target)) {
      return None;
    }
    // In 5.5 a CLOSE before JMP can end a captured block in the
    // ordinary then arm. A transfer out of that block also leaves a
    // lexical CLOSE on the other path, or lands at the loop's CLOSE.
    let closes = self.transfer_close(pc).is_some_and(|base| {
      self.f.compiler.gotos.can_omit_close()
        || self.captured_at(pc - 1) & !Registers::below(base) == Registers::EMPTY
        || matches!(self.ins(pc + 1), Some((Op::Close, next, ..)) if next == base)
        || self.closes_at_terminal_label(pc, base)
    });
    // A goto that is the last statement of a then arm can be
    // followed by an unreachable jump over the else. Although both
    // jumps can reach the loop's CLOSE, only the first is a goto.
    let skips_else = self.f.compiler.gotos == GotoMode::SeparateJump
      && pc >= 2
      && !self.f.code[pc - 2].op.is_test()
      && self.plain_jump_target(pc - 1) == Some(target);
    let separate = self.f.compiler.gotos.can_omit_close()
      && !skips_else
      && pc > 0
      && !self.f.code[pc - 1].op.is_test()
      && (label.arm_join.is_some_and(|join| pc < join) && self.f.code[pc - 1].op != Op::Jmp
        || matches!(self.ins(target), Some((Op::Close, ..)))
        || self.plain_jump_target(pc - 1).is_some_and(|to| {
          to == pc + 1
            || to == pc + 2
            || self.f.compiler.gotos == GotoMode::SeparateJump
              && to > pc + 2
              && self.plain_jump_target(pc + 1) == Some(to)
        }));
    // A transfer across nested loops needs no close when the
    // destination preserves all captured locals. A second consecutive
    // jump can still be an explicit transfer if the first exits the loop.
    let unmarked = self.attempt.labels.is_some()
      && (pc == 0
        || self.f.code[pc - 1].op != Op::Jmp
        || loop_exit.is_some_and(|exit| self.plain_jump_target(pc - 1) == Some(exit)))
      && self.f.compiler.gotos.can_omit_close();
    // A later explicit goto establishes the terminal label. An
    // isolated earlier back edge can then end a separate guard. A pair
    // of consecutive jumps must retain the one skipping the else arm.
    let threaded = label.last_guarded_jump.is_some_and(|later| later >= pc + 2)
      && target < pc
      && self.unconditional_back_edge(pc).is_some()
      && self.f.code[pc - 1].op != Op::Jmp
      && self.plain_jump_target(pc + 1).is_none()
      && self.transfer_close(pc).is_none();
    let direct =
      self.f.compiler.gotos == GotoMode::DirectBranch && pc > 0 && self.f.code[pc - 1].op.is_test();
    if marked
      || closes
      || separate
      || unmarked
      || threaded
      || direct
      || self.doubled_back_edge(pc, target)
    {
      return Some(label.transfer(site));
    }
    None
  }

  pub(super) fn lift_jump(
    &mut self,
    instruction: BlockInstruction<'_>,
    bounds: &RegionBounds,
    body: &mut Vec<Stmt>,
    offsets: &mut BTreeMap<usize, usize>,
  ) -> Option<JumpStep> {
    let pc = instruction.pc;
    // A threaded latch can land on the following instruction. An
    // explicit goto would add a reserved CLOSE in Lua 5.5. An empty
    // else arm emits the single ordinary jump that remains here.
    if self.explicit_transfers().is_some()
      && self.f.compiler.gotos == GotoMode::ReservedClose
      && self.f.code[pc].origin == crate::bytecode::WordOrigin::Ordinary
      && self.plain_jump_target(pc) == Some(pc + 1)
    {
      return Some(JumpStep::Arm {
        statement: Stmt::If(
          Condition::synthetic(Expr::Bool(true)),
          vec![],
          vec![Stmt::Empty],
        ),
        continuation: pc + 1,
      });
    }
    if let Some(statement) = self.iteration_jump(pc, bounds.loop_exit) {
      return Some(JumpStep::Goto(statement));
    }
    let jump = instruction.exit.jump()?;
    let target = bounds.target(jump);
    if Some(target) == bounds.loop_exit {
      return Some(JumpStep::Break);
    }
    if let Some((statement, continuation)) = self.skipped_literal_return(pc, bounds) {
      return Some(JumpStep::Arm {
        statement,
        continuation,
      });
    }
    if self.f.compiler.may_jump_on_true_literal {
      if self.optimization != OptimizationLevel::Roundtrip && self.retained_tests.is_some() {
        if let Some((statement, continuation)) = self.disjunction_returns(pc, target, bounds) {
          return Some(JumpStep::Arm {
            statement,
            continuation,
          });
        }
      }
      if let Some((statement, continuation)) = self.lift_jump_guard(pc, bounds) {
        return Some(JumpStep::Arm {
          statement,
          continuation,
        });
      }
    }
    if self.optimization == OptimizationLevel::Roundtrip {
      if let Some((statement, continuation)) = self
        .literal_jump_value(pc, bounds.end)
        .or_else(|| self.lift_true_disjunction(pc, bounds))
        .or_else(|| self.lift_skipped_literal_elseif(pc, bounds))
        .or_else(|| self.lift_threaded_arm(pc, bounds, body, offsets))
      {
        return Some(JumpStep::Arm {
          statement,
          continuation,
        });
      }
    }
    if target == bounds.end {
      if self.optimization == OptimizationLevel::Roundtrip
        && pc + 1 == bounds.end
        && jump > pc + 1
        && self.plain_jump_target(pc) == Some(jump)
        && (self.plain_jump_target(pc + 1) == Some(jump)
          || pc
            .checked_sub(1)
            .and_then(|previous| self.plain_jump_target(previous))
            == Some(jump))
      {
        // A nested arm can end with two jumps to the same join.
        // The single-iteration break emits the inner jump in both
        // Lua 5.1 compilers.
        return Some(JumpStep::Arm {
          statement: Stmt::Repeat(
            vec![Stmt::Break],
            Condition::synthetic(Expr::Bool(true)),
            None,
            None,
          ),
          continuation: bounds.end,
        });
      }
      return Some(JumpStep::End);
    }
    (self.attempt.graph_budget.is_some() && pc < target && target < bounds.end)
      .then_some(JumpStep::Forward(target))
  }

  // Lua 5.1.2 emits a plain jump for the true operand in
  // "if true or condition then ...". The skipped predicate still has
  // a test whose fallthrough is the target of that first jump.
  fn lift_true_disjunction(&mut self, pc: usize, bounds: &RegionBounds) -> Option<(Stmt, usize)> {
    let body = self.plain_jump_target(pc)?;
    if !self.f.compiler.may_jump_on_true_literal || body >= bounds.end {
      return None;
    }
    if let Some(arms) = self.disjunction_returns(pc, body, bounds) {
      return Some(arms);
    }
    // A literal can leave a jump directly to the next instruction.
    // An empty else emits that jump on both Lua 5.1 compilers.
    if body == pc + 1 {
      return Some((
        Stmt::If(
          Condition::synthetic(Expr::Bool(true)),
          vec![],
          vec![Stmt::Empty],
        ),
        body,
      ));
    }
    if body < pc + 3 {
      return None;
    }
    let test = self.next_guard_test(pc + 1, body)?;
    if test + 2 != body {
      return None;
    }
    let join = self.plain_jump_target(test + 1)?;
    if join <= body
      || join > bounds.end
      || self.has_external_entry(pc, join)
      || self.cuts_loop(pc, join)
      || self.plain_jump_target(join - 1).is_some()
    {
      return None;
    }
    let saved = self.attempt.checkpoint();
    let lifted = (|| {
      let (right, _) = self.inline_guard_operand(pc + 1, test, bounds.depth)?;
      let arm = self.region(body, join, bounds.depth + 1, bounds.loop_exit)?;
      let condition = binary("or", Expr::Bool(true), right);
      Some((
        Stmt::If(Condition::synthetic(condition), arm, Vec::new()),
        join,
      ))
    })();
    if lifted.is_none() {
      self.attempt.restore(saved);
    }
    lifted
  }

  fn lift_skipped_literal_elseif(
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
    // Lua threads each constant-false test directly to the else arm.
    // The skipped bodies still end in jumps to the common continuation.
    let mut heads = vec![pc];
    heads.extend((pc + 2..otherwise - 1).filter(|&head| {
      self.plain_jump_target(head) == Some(otherwise)
        && self.plain_jump_target(head - 1) == Some(join)
    }));
    // Lua 5.1.2 can emit a plain jump for a single false guard.
    if heads.len() < 2 && !self.f.compiler.may_jump_on_true_literal {
      return None;
    }
    heads.push(otherwise);
    let saved = self.attempt.checkpoint();
    let depth = bounds.depth + 1;
    let loop_exit = bounds.loop_exit;
    let result = (|| {
      let mut arms = heads
        .windows(2)
        .map(|pair| {
          let statements = LowerRetainedRange.apply(RegionInput {
            lift: self,
            start: pair[0] + 1,
            end: pair[1] - 1,
            depth,
            loop_exit,
          })?;
          Some((Condition::synthetic(Expr::Bool(false)), statements))
        })
        .collect::<Option<Vec<_>>>()?;
      let tail = self.else_region(otherwise, join, depth, loop_exit)?;
      if arms.len() == 1 {
        let (test, yes) = arms.pop()?;
        return Some((Stmt::If(test, yes, tail), join));
      }
      Some((Stmt::ElseIf(arms, tail), join))
    })();
    if result.is_none() {
      self.attempt.restore(saved);
    }
    result
  }

  fn lift_threaded_arm(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
    body: &mut Vec<Stmt>,
    offsets: &mut BTreeMap<usize, usize>,
  ) -> Option<(Stmt, usize)> {
    let RegionBounds {
      start,
      end,
      depth,
      loop_exit,
      ..
    } = *bounds;
    let arm_target = |target| bounds.arm_target(target);
    let after = self.skipped_arm_end(pc, end, arm_target).filter(|&after| {
      (after == end || !self.ins(after).is_some_and(|i| i.0 == Op::TForLoop))
        && !self.cuts_loop(pc, after)
    })?;
    // Lua can thread a constant arm's skip through the enclosing join.
    let saved = self.attempt.checkpoint();
    let frame_start = self
      .prepared_value_base(pc + 1, after)
      .or_else(|| {
        let test = self.next_guard_test(pc + 1, after)?;
        self.branch_value_base(test)
      })
      .and_then(|base| {
        let reference = self.folded_string_anchor(start..pc);
        self.private_frame_start(start, pc, base, reference)
      });
    let split = frame_start.filter(|&at| at > start).and_then(|at| {
      let RegionOutput {
        statements: outer,
        continuation: split,
      } = LowerRegion.apply(RegionInput {
        lift: self,
        start,
        end: at,
        depth: depth + 1,
        loop_exit,
      })?;
      if split != at {
        return None;
      }
      let RegionOutput {
        statements: taken,
        continuation: finish,
      } = LowerRegion.apply(RegionInput {
        lift: self,
        start: at,
        end: pc,
        depth: depth + 1,
        loop_exit,
      })?;
      (finish == pc && !taken.is_empty()).then_some((at, outer, taken))
    });
    if split.is_none() {
      self.attempt.restore(saved);
    }
    let owns_prefix = frame_start == Some(start) || split.is_some();
    let taken_start = split.as_ref().map_or(start, |(at, ..)| *at);
    let literal_prefix = taken_start < pc
      && (owns_prefix
        || (start..pc).all(|at| {
          self.ins(at).is_some_and(|(op, ..)| {
            op.is_plain_load()
              || op.is_operator()
              || matches!(
                op,
                Op::SetGlobal | Op::SetUpval | Op::SetTable | Op::NewTable | Op::Call
              )
          })
        }) && !self.cuts_loop(start, pc));
    let prefix_condition = literal_prefix
      .then(|| self.folded_string_condition(taken_start..pc))
      .flatten();
    let arm = if prefix_condition.is_some() {
      self.else_region(pc + 1, after, depth + 1, loop_exit)
    } else {
      LowerRetainedRange.apply(RegionInput {
        lift: self,
        start: pc + 1,
        end: after,
        depth: depth + 1,
        loop_exit,
      })
    };
    let Some(mut arm) = arm.filter(|arm| {
      // A lone loop exit can belong to a preceding guard.
      !arm.is_empty() && !matches!(arm.as_slice(), [Stmt::Break] if !body.is_empty())
    }) else {
      self.attempt.restore(saved);
      return None;
    };
    if !owns_prefix && prefix_condition.is_none() {
      if let Some((test, else_arm, join)) = self.else_after_skipped_return(pc, after, bounds, &arm)
      {
        let Some(Stmt::If(_, yes, _)) = arm.pop() else {
          unreachable!();
        };
        // Lua 5.1.2 threads the false term past its own branch. Keep
        // the following predicate and common else join in the same if.
        let never = Expr::Unary(UnaryOp::Not, Box::new(Expr::Bool(true)));
        return Some((
          Stmt::If(
            Condition::synthetic(binary("and", never, test)),
            yes,
            else_arm,
          ),
          join,
        ));
      }
    }
    let (test, taken) = if let Some((at, outer, taken)) = split {
      *body = outer;
      offsets.retain(|&head, _| head <= at);
      if let Some(index) = offsets.get_mut(&at) {
        *index = body.len();
      }
      (prefix_condition.unwrap_or(Expr::Bool(true)), taken)
    } else if owns_prefix || prefix_condition.is_some() {
      (
        prefix_condition.unwrap_or(Expr::Bool(true)),
        std::mem::take(body),
      )
    } else {
      let literal = self.folded_string_condition(pc + 1..self.f.code.len());
      (literal.unwrap_or(Expr::Bool(true)), Vec::new())
    };
    Some((Stmt::If(Condition::synthetic(test), taken, arm), after))
  }

  fn else_after_skipped_return(
    &mut self,
    jump: usize,
    start: usize,
    bounds: &RegionBounds,
    arm: &[Stmt],
  ) -> Option<(Expr, Vec<Stmt>, usize)> {
    let [setup @ .., Stmt::If(test, yes, no)] = arm else {
      return None;
    };
    let join = bounds.target(self.plain_jump_target(start.checked_sub(1)?)?);
    if !no.is_empty()
      || !matches!(yes.last(), Some(Stmt::Return { .. }))
      || !(start + 1..=bounds.end).contains(&join)
      || bounds.loop_exit == Some(join)
      || self.cuts_loop(start, join)
      || self.has_external_entry(start, join)
    {
      return None;
    }
    let saved = self.attempt.checkpoint();
    let lifted = (|| {
      let test = if setup.is_empty() {
        test.expr.clone()
      } else {
        let guard = self.next_guard_test(jump + 1, start - 1)?;
        let (test, written) =
          self.inline_operand(jump + 1, guard, test.expr.clone(), bounds.depth)?;
        if !self.dead_on_edges(guard, written) {
          return None;
        }
        test
      };
      let otherwise = self.else_region(start, join, bounds.depth + 1, bounds.loop_exit)?;
      (!otherwise.is_empty()).then_some((test, otherwise, join))
    })();
    if lifted.is_none() {
      self.attempt.restore(saved);
    }
    lifted
  }

  pub(super) fn lift_conditional(
    &mut self,
    instruction: BlockInstruction<'_>,
    bounds: &RegionBounds,
    body: &mut Vec<Stmt>,
    offsets: &mut BTreeMap<usize, usize>,
  ) -> Option<BranchStep> {
    let first = instruction.pc;
    let RegionBounds {
      end,
      depth,
      loop_exit,
      ..
    } = *bounds;
    let local_target = |target| bounds.target(target);
    if first + 1 >= end || self.ins(first + 1)?.0 != Op::Jmp {
      return None;
    }
    if let Some(step) = self.discarded_boolean(first, end, body) {
      return Some(step);
    }
    if let Some(branch) = self.literal_return(first, bounds, body) {
      return Some(branch);
    }
    if let Some((join, value)) = self.literal_boolean_value(first, first, end, None) {
      return Some(BranchStep::value(join, value));
    }
    if let Some((join, value)) = self.literal_true_with_local_fallback(first, end) {
      return Some(BranchStep::value(join, value));
    }
    if let Some(branch) = self.lift_literal_guard(first, bounds) {
      return Some(branch);
    }
    let is_test_set = matches!(instruction.operation, Operation::TestSet(_));
    if self.attempt.graph_budget.is_some() && !is_test_set {
      if let Some((join, chain)) = self.elseif_chain(first, end, depth, loop_exit) {
        return Some(BranchStep::plain(join, chain));
      }
    }
    let saved = self.attempt.checkpoint();
    if let Some((join, value)) = self.guarded_nil_value(first, end, depth) {
      return Some(BranchStep::value(join, value));
    }
    self.attempt.restore(saved);
    let value_end = self
      .plain_jump_target(first + 1)
      .filter(|&target| {
        target < end
          && matches!(self.ins(first), Some((Op::Test, register, _, 0, _))
          if self.materialized_fallback_binding(target, end) == Some(register))
      })
      .unwrap_or(end);
    let region =
      AnalyzeValueRegion::new(&self.graph, self.blocks.as_ref()).analyze(first..value_end);
    if let Some(plan) = region.and_then(|region| {
      PlanValueGroup.plan(ValueGroupInput {
        lift: self,
        region,
        end,
        depth,
        operand_results: bounds.operand_results,
      })
    }) {
      let group = LiftValueGroup.apply(plan);
      return Some(BranchStep {
        continuation: group.instructions.end,
        output: BranchOutput::GroupedValue(group),
      });
    }
    if is_test_set {
      let (statement, continuation) = self.raise_test_set(first, bounds)?;
      // A conditional copy to an existing local can be the last RHS.
      // Both exits reach the same instruction, so preceding operands
      // remain available to the stores that follow it.
      if matches!(statement, Stmt::Set(..)) && self.plain_jump_target(first + 1) == Some(first + 2)
      {
        return Some(BranchStep::value(continuation, statement));
      }
      return Some(BranchStep::scoped(continuation, statement));
    }

    if let Some((statement, end)) = self.lift_jump_guard(first, bounds) {
      return Some(BranchStep::scoped(end, statement));
    }
    if let Some((after, statement)) = (PlanLoopBreakGuard {
      first,
      bounds,
      prefix: body,
    })
    .plan(self)
    {
      return Some(BranchStep::plain(after, statement));
    }
    let (last, predicate) = match self.compound_guard(first, end, depth, local_target, loop_exit) {
      Some(compound) => compound,
      None => (first, self.condition(first, self.predicate(first)?)),
    };
    let raw_jump = self.target(last + 1)?;
    // Two consecutive gotos can end an arm and its enclosing test.
    // A failed test is threaded to the second destination. End the arm
    // before the second transfer so both labels stay in the outer scope.
    if let Some(at) = self.attempt.labels.as_ref().and_then(|labels| {
      labels.targets.iter().copied().find(|&at| {
        at > last + 3
          && at < raw_jump
          && at < end
          && self.plain_jump_target(at - 1) == Some(raw_jump)
          && self.plain_jump_target(at - 2) == Some(at)
      })
    }) {
      let arm = self.region(last + 2, at - 1, depth + 1, loop_exit)?;
      return Some(BranchStep::scoped(
        at - 1,
        Stmt::If(predicate, arm, Vec::new()),
      ));
    }
    // The false edge can be threaded through the goto that opens
    // the else arm. A back edge to the following label still needs
    // that arm, and the preceding jump identifies the common exit.
    if self.explicit_transfers().is_some()
      && self.f.compiler.gotos != GotoMode::DirectBranch
      && raw_jump < end
      && self.has_label(raw_jump)
    {
      if let Some((at, join)) = (last + 4..raw_jump).rev().find_map(|at| {
        if self.plain_jump_target(at) != Some(raw_jump) || !self.has_label(at + 1) {
          return None;
        }
        let join = self.plain_jump_target(at - 1)?;
        (join > raw_jump && join <= end).then_some((at, join))
      }) {
        let yes = self.region(last + 2, at - 1, depth + 1, loop_exit)?;
        let no = self.else_region(at, join, depth + 1, loop_exit)?;
        return Some(BranchStep::scoped(join, Stmt::If(predicate, yes, no)));
      }
    }
    let jump = local_target(raw_jump);
    let test = LiftedTest {
      first,
      last,
      raw_jump,
      jump,
      predicate,
    };
    let fall = test.fallthrough();
    // Keep a threaded break on the fallthrough path so the goto
    // retains the enclosing block's lexical close.
    let after = if fall + 1 < end
      && self.test_threads_past_goto(fall, raw_jump)
      && (self.scope_exit(fall).is_some()
        || self
          .plain_jump_target(fall)
          .is_some_and(|to| self.has_label(to)))
    {
      fall + 1
    } else {
      jump
    };
    if after <= end
      && (after == fall + 1 || after == fall + 2 && matches!(self.ins(fall), Some((Op::Close, ..))))
    {
      if let Some(skip) = self.iteration_jump(after - 1, bounds.loop_exit) {
        // A jump can stand in for its CLOSE while upvalues are native.
        // Preserve the instruction on a retry with explicit cells.
        let mut arm = Vec::new();
        if after == fall + 2 && self.attempt.possible_cells != Registers::EMPTY {
          let (_, base, ..) = self.ins(fall)?;
          arm.extend(self.lift_local_close(fall, fall + 1, after, base, &[]));
        }
        arm.push(skip);
        return Some(BranchStep::scoped(
          after,
          Stmt::If(test.predicate, arm, Vec::new()),
        ));
      }
    }
    // The failed test restarts the loop directly. The fallthrough break
    // still precedes the unconditional latch emitted by `while true`.
    if self.optimization == OptimizationLevel::Roundtrip
      && loop_exit == Some(fall + 2)
      && fall + 1 <= end
      && self.unconditional_back_edge(fall + 1) == Some(raw_jump)
      && matches!(self.ins(fall), Some((Op::Jmp, ..)))
      && self.target(fall) == loop_exit
    {
      // A bare break would become the test's own jump on these
      // compilers. A lexical block keeps the two transfers distinct.
      let arm = if self.f.compiler.breaks == BreakMode::DirectBranch {
        Stmt::Locals(
          Registers::EMPTY,
          vec![Stmt::Break],
          super::LocalScopeEnd::Explicit,
        )
      } else {
        Stmt::Break
      };
      return Some(BranchStep::plain(
        fall + 1,
        Stmt::If(test.predicate, vec![arm], Vec::new()),
      ));
    }
    // A Lua 5.2 or 5.3 break can share the loop's final close. Its nonzero
    // jump level distinguishes it from a plain jump to the join.
    let closing_break = jump == end
      && Some(end) == loop_exit
      && self.f.compiler.closes == CloseMode::Jump
      && matches!((self.ins(last + 1), self.ins(end)), (Some((Op::Jmp, level, ..)), Some((Op::Close, base, ..))) if level == base + 1);
    // A direct branch can share its test with the first goto of a
    // then arm. Keep both jumps and any unreachable code between them
    // and their destinations.
    if (self.is_shared_close(last + 1)
      || self.has_label(raw_jump)
        && self.plain_jump_target(last + 2) == loop_exit
        && loop_exit.is_some()
      || self.f.compiler.gotos == GotoMode::DirectBranch && self.explicit_transfers().is_some()
      || jump > end
      || raw_jump < first
        && jump != end
        && !(self.f.compiler.gotos == GotoMode::SeparateJump
          && jump + 1 == end
          && self.plain_jump_target(jump) == Some(raw_jump))
      || self
        .skipped_arm(fall)
        .is_some_and(|(_, exit)| self.has_label(exit)))
      && (self.attempt.labels.is_some() || self.active_iteration_label(raw_jump).is_some())
      && self.f.compiler.breaks == BreakMode::DirectBranch
    {
      if let Some(skip) = self.iteration_jump(last + 1, loop_exit) {
        return Some(BranchStep::plain(
          fall,
          Stmt::If(
            test.predicate.map_expr(super::invert_guard),
            vec![skip],
            Vec::new(),
          ),
        ));
      }
    }
    if jump > end || closing_break {
      return self.lift_conditional_break(test, bounds);
    }
    if jump <= last {
      return self.lift_backward_test(test, body, offsets);
    }
    if jump < fall {
      return None;
    }
    if let Some(repeat) = self.lift_single_pass_break(&test, bounds) {
      return Some(BranchStep::scoped(jump, repeat));
    }
    if let Some(branch) = self.lift_skipped_literal_guard(&test, bounds) {
      return Some(branch);
    }

    // Lua can intern a truthy literal after an equality test even when
    // both edges reach the same instruction.
    let equality_constant = match instruction.operation {
      Operation::Test(Test::Compare {
        operator: Comparison::Equal,
        left,
        right,
        sense: 1,
      }) => left.constant().max(right.constant()),
      _ => None,
    };
    if let Some(index) = equality_constant.filter(|_| {
      self.optimization == OptimizationLevel::Roundtrip && test.is_single() && raw_jump == fall
    }) {
      let references = self.first_constant_references();
      let unused = index + 1;
      if references.get(index) == Some(&last)
        && references.get(unused) == Some(&usize::MAX)
        && self
          .f
          .constants
          .get(unused)
          .and_then(Constant::as_string)
          .is_some()
      {
        let condition = test
          .predicate
          .map_expr(|expr| binary("or", negate(expr), Expr::K(unused)));
        return Some(BranchStep::plain(
          fall,
          Stmt::If(condition, Vec::new(), Vec::new()),
        ));
      }
    }
    let saved = self.attempt.checkpoint();
    if let Some(value) = self.rejoined_value(&test, bounds, body) {
      return Some(value);
    }
    self.attempt.restore(saved);
    if let Some(value) = self.guarded_update(first, last, jump, depth, &test.predicate) {
      return Some(BranchStep::plain(jump, value));
    }
    let saved = self.attempt.checkpoint();
    if let Some((join, value)) =
      self.guarded_boolean_tail(first, fall, raw_jump, end, depth, &test.predicate)
    {
      return Some(BranchStep::value(join, value));
    }
    self.attempt.restore(saved);
    let saved = self.attempt.checkpoint();
    if let Some((join, value)) =
      self.coerced_choice(first, fall, raw_jump, end, depth, &test.predicate)
    {
      return Some(BranchStep::value(join, value));
    }
    self.attempt.restore(saved);
    if let Some((join, value)) = self.boolean_value(first, fall, jump, end, &test.predicate) {
      return Some(BranchStep::value(join, value));
    }
    if let Some(step) = self.guarded_value(last, jump, end, depth, loop_exit, &test.predicate) {
      return Some(step);
    }
    self.lift_statement_branch(test, bounds, body, offsets)
  }

  fn lift_literal_guard(&mut self, test: usize, bounds: &RegionBounds) -> Option<BranchStep> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let body_start = test + 4;
    let skip = self.plain_jump_target(test + 1)?;
    // Lua 5.1.2 can emit a jump over the false literal's jump for
    // `if value and true or false then`.
    if !(body_start..=bounds.end).contains(&skip)
      || self.plain_jump_target(test + 2) != Some(body_start)
      || self.plain_jump_target(test + 3) != Some(skip)
      || self.has_external_entry(test, body_start)
    {
      return None;
    }
    let mut region =
      self.analyze_branch(test..=test, bounds, self.attempt.graph_budget.is_some())?;
    if region.on_jump_copy.is_some() || !region.then_arm.contains(&body_start) {
      return None;
    }
    region.then_arm.start = body_start;
    let predicate = self.branch_predicate(test)?;
    // A jump to the true half of a LOADBOOL pair supplies a strict
    // boolean, even for a nil operand. Keep NOT on the tested operand.
    // In Lua 5.1.2, negating the whole guard in an "or" expression can
    // compile to TESTSET and return that operand instead.
    let bypass = matches!(
      self.graph.at(test)?.operation,
      Operation::Test(Test::Truth {
        jump_on_truthy: false,
        ..
      })
    ) && self
      .graph
      .lift(skip)
      .ok()
      .and_then(|load| load.boolean_load(true, false))
      .is_some_and(|dst| {
        self
          .graph
          .lift(skip - 1)
          .is_ok_and(|load| load.boolean_load(false, true) == Some(dst))
      });
    let condition = if bypass {
      negate(binary(
        "and",
        binary("or", negate(predicate), Expr::Bool(false)),
        Expr::Bool(true),
      ))
    } else {
      binary(
        "or",
        binary("and", predicate, Expr::Bool(true)),
        Expr::Bool(false),
      )
    };
    let saved = self.attempt.checkpoint();
    let lifted = LiftBranchRegion.apply(BranchInput {
      condition: self.condition(test, condition),
      lift: self,
      region,
      depth: bounds.depth + 1,
      loop_exit: bounds.loop_exit,
      retain_copy_source: false,
    });
    if lifted.is_none() {
      self.attempt.restore(saved);
    }
    lifted.map(|(statement, join)| BranchStep::scoped(join, statement))
  }

  // In a repeat with a literal true test there is no back edge. When
  // the else arm is a break, Lua threads the failed test to the exit.
  // The jump over the unused break still separates the successful arm
  // from the final statements of the iteration.
  fn lift_single_pass_break(&mut self, test: &LiftedTest, bounds: &RegionBounds) -> Option<Stmt> {
    let exit = test.jump;
    let fall = test.fallthrough();
    if self.optimization != OptimizationLevel::Roundtrip
      || exit != test.raw_jump
      || exit <= fall + 2
      || Some(exit) == bounds.loop_exit
    {
      return None;
    }
    self.try_lower(|lift| {
      let depth = bounds.depth + 1;
      let (after, yes) = lift.terminal_else_break(fall, exit, exit, depth, |target| target)?;
      if after >= exit
        || lift.has_external_entry(test.first, exit)
        || lift.cuts_loop(test.first, exit)
      {
        return None;
      }
      let mut body = vec![Stmt::If(test.predicate.clone(), yes, vec![Stmt::Break])];
      body.extend(lift.region(after, exit, depth, Some(exit))?);
      Some(Stmt::Repeat(
        body,
        Condition::synthetic(Expr::Bool(true)),
        None,
        None,
      ))
    })
  }

  fn lift_skipped_literal_guard(
    &mut self,
    test: &LiftedTest,
    bounds: &RegionBounds,
  ) -> Option<BranchStep> {
    let guard_end = test.fallthrough();
    let body_start = guard_end + 1;
    if self.optimization != OptimizationLevel::Roundtrip && self.retained_tests.is_none() {
      return None;
    }
    let literal_jump = self.plain_jump_target(guard_end)?;
    // Lua 5.1.2 leaves a jump for the constant in "guard or false".
    // The predicate jumps past it into the body. With "guard and false"
    // both jumps bypass the body. In a compiler without goto, the
    // forward jump ending that body identifies the else arm. It can
    // still determine the stack size even if neither arm returns.
    let disjunction =
      test.jump == body_start && test.is_single() && self.f.compiler.may_jump_on_true_literal;
    let otherwise = if disjunction {
      literal_jump
    } else if test.jump > body_start && bounds.target(literal_jump) == test.jump {
      test.jump
    } else {
      return None;
    };
    if otherwise <= body_start + 1 || otherwise >= bounds.end {
      return None;
    }
    let then_end = otherwise - 1;
    let join = bounds.arm_target(self.plain_jump_target(then_end)?);
    if !(otherwise + 1..=bounds.end).contains(&join)
      || self.cuts_loop(body_start, join)
      || self.has_external_entry(test.first, join)
      || !self.f.compiler.may_jump_on_true_literal
        && !matches!(self.ins(then_end - 1), Some((Op::Return, ..)))
    {
      return None;
    }
    let mut condition = test.predicate.clone().map_expr(|expr| {
      if disjunction {
        binary("or", negate(expr), Expr::Bool(false))
      } else {
        binary("and", expr, Expr::Bool(false))
      }
    });
    if !disjunction {
      condition.mark_jump_literal(self);
    }
    let saved = self.attempt.checkpoint();
    let lifted = LiftBranchRegion.apply(BranchInput {
      condition,
      lift: self,
      region: BranchRegion {
        then_arm: body_start..then_end,
        else_arm: Some(BranchElse::Lexical(otherwise..join)),
        on_jump_copy: None,
        continuation: join,
      },
      depth: bounds.depth + 1,
      loop_exit: bounds.loop_exit,
      retain_copy_source: false,
    });
    if lifted.is_none() {
      self.attempt.restore(saved);
    }
    lifted.map(|(statement, join)| BranchStep::scoped(join, statement))
  }

  fn lift_conditional_break(
    &mut self,
    test: LiftedTest,
    bounds: &RegionBounds,
  ) -> Option<BranchStep> {
    let exit = bounds.loop_exit.filter(|&exit| exit == test.jump)?;
    let (fall, end, depth) = (test.fallthrough(), bounds.end, bounds.depth + 1);
    let local_target = |target| bounds.target(target);
    if let Some((after, yes)) = self.terminal_else_break(fall, end, exit, depth, local_target) {
      let condition = if test.is_single() {
        self.condition(test.first, self.branch_predicate(test.last)?)
      } else {
        test.predicate
      };
      return Some(BranchStep::plain(
        after,
        Stmt::If(condition, yes, vec![Stmt::Break]),
      ));
    }
    if let Some(yes) = self.terminal_shared_break(fall, end, exit, depth, local_target) {
      let condition = if test.is_single() {
        self.condition(test.first, self.branch_predicate(test.last)?)
      } else {
        test.predicate
      };
      return Some(BranchStep::pair(
        end,
        [Stmt::If(condition, yes, Vec::new()), Stmt::Break],
      ));
    }
    // Lua 5.2 and 5.3 jump from each test to the loop exit. Invert
    // the individual tests to avoid materializing a NOT before the last
    // branch of a compound break condition.
    let condition = if self.f.compiler.breaks == BreakMode::DirectBranch {
      let predicate = if test.is_single() {
        self.condition(test.first, self.branch_predicate(test.last)?)
      } else {
        test.predicate
      };
      predicate.map_expr(super::invert_guard)
    } else {
      test.predicate.map_expr(negate)
    };
    Some(BranchStep::plain(
      fall,
      Stmt::If(condition, vec![Stmt::Break], Vec::new()),
    ))
  }

  fn lift_backward_test(
    &self,
    test: LiftedTest,
    body: &mut Vec<Stmt>,
    offsets: &mut BTreeMap<usize, usize>,
  ) -> Option<BranchStep> {
    let fall = test.fallthrough();
    let mut repeated = body.split_off(*offsets.get(&test.jump)?);
    offsets.retain(|&offset, _| offset < test.jump);
    if has_free_break(&repeated) {
      return None;
    }
    let scope = self.conditional_scope(&mut repeated, test.jump, test.last, fall);
    let base = retained_repeat_test_base(&test.predicate);
    Some(BranchStep::plain(
      fall,
      Stmt::Repeat(repeated, test.predicate, scope, base),
    ))
  }

  fn lift_statement_branch(
    &mut self,
    mut test: LiftedTest,
    bounds: &RegionBounds,
    body: &mut Vec<Stmt>,
    offsets: &mut BTreeMap<usize, usize>,
  ) -> Option<BranchStep> {
    let RegionBounds {
      start,
      end,
      depth,
      loop_exit,
      ..
    } = *bounds;
    let (fall, depth) = (test.fallthrough(), depth + 1);
    let local_target = |target| bounds.target(target);
    if test.is_single() {
      // A folded literal can pin locals below the next test's
      // temporary even when both statement arms release them.
      test.predicate.expr = self.branch_predicate(test.last)?;
      if let Some(base) = self.literal_test_base(test.last, test.predicate.prepared_inputs()) {
        super::guards::reserve_condition_inputs(&mut test.predicate.expr, base);
      }
      // An explicit guard can jump directly to a loop header or past
      // the enclosing else. A short-circuit assignment would join at
      // the closing jump itself.
      if self.optimization == OptimizationLevel::Roundtrip
        && test.jump > fall
        && ((test.raw_jump < test.first
          && (test.jump == fall + 1
            || self.unconditional_back_edge(test.jump) == Some(test.raw_jump)))
          || (test.raw_jump > test.jump
            && self.plain_jump_target(test.jump) == Some(test.raw_jump)))
      {
        let tested = match &mut test.predicate.expr {
          Expr::Unary(UnaryOp::Not, inner) => inner.as_mut(),
          value => value,
        };
        if let Expr::Reg(reg) = tested {
          if self.graph.value_destination(test.jump - 1) == Some(*reg) {
            *tested = Expr::RetainedLocal(*reg);
          }
        }
      }
    }
    let saved = self.attempt.checkpoint();
    if self
      .inline_guard_before_capture(
        test.first,
        start,
        bounds.depth,
        body,
        &mut test.predicate.expr,
      )
      .is_none()
    {
      self.attempt.restore(saved);
    }
    // A jump over an else can be threaded through the arm's final
    // break or goto. The reserved CLOSE belongs only to the latter.
    // Recover the shared transfer once, outside the nested if.
    if test.jump > fall
      && test.jump + 1 < end
      && test.raw_jump == test.jump
      && self.f.code[end - 1].origin == crate::bytecode::WordOrigin::ReservedClose
      && self.f.code[test.jump - 1].origin != crate::bytecode::WordOrigin::ReservedClose
      && self
        .plain_jump_target(end - 1)
        .is_some_and(|target| self.plain_jump_target(test.jump - 1) == Some(target))
    {
      let saved = self.attempt.checkpoint();
      if let Some((yes, no)) = self.else_arms(fall, test.jump, end - 1, depth, loop_exit) {
        return Some(BranchStep::scoped(
          end - 1,
          Stmt::If(test.predicate, yes, no),
        ));
      }
      self.attempt.restore(saved);
    }
    // An explicit goto or break belongs inside the taken arm.
    // Preserve it even if both arms could share the following statements.
    if test.jump > fall + 1
      && test.raw_jump == test.jump
      && test.jump <= end
      && (self.f.code[test.jump - 1].origin == crate::bytecode::WordOrigin::ReservedClose
        && (self.iteration_jump(test.jump - 1, loop_exit).is_some()
          || loop_exit.is_some_and(|exit| self.plain_jump_target(test.jump - 1) == Some(exit)))
        || self.f.compiler.gotos == GotoMode::SeparateJump
          && self.unconditional_back_edge(test.jump - 1).is_some()
          && self.iteration_jump(test.jump - 1, loop_exit).is_some())
      && !self.has_external_entry(fall, test.jump)
    {
      let saved = self.attempt.checkpoint();
      if let Some(arm) = LowerRegion
        .apply(RegionInput {
          lift: self,
          start: fall,
          end: test.jump,
          depth,
          loop_exit,
        })
        .filter(|arm| arm.continuation == test.jump)
      {
        return Some(BranchStep::scoped(
          test.jump,
          Stmt::If(test.predicate, arm.statements, Vec::new()),
        ));
      }
      self.attempt.restore(saved);
    }
    // A jump to an iteration label already exits the arm. Sharing
    // the suffix can swallow the skipped close and turn a captured
    // local into a loop control slot in another arm.
    let allow_shared = self.attempt.graph_budget.is_some()
      && (self.attempt.iteration_labels.is_empty()
        || !(fall..test.jump)
          .any(|pc| self.f.code[pc].op == Op::Jmp && self.iteration_jump(pc, loop_exit).is_some()));
    if test.raw_jump == test.jump {
      if let Some(region) = self.analyze_branch(test.first..=test.last, bounds, allow_shared) {
        return LiftBranchRegion
          .apply(BranchInput {
            condition: test.predicate,
            lift: self,
            region,
            depth,
            loop_exit,
            retain_copy_source: false,
          })
          .map(|(statement, continuation)| BranchStep::scoped(continuation, statement));
      }
    }
    if allow_shared {
      if let Some(join) = self
        .forward_join(fall, test.jump, end, loop_exit, local_target)
        .filter(|&join| !self.cuts_loop(test.last, join))
      {
        let yes = self.region(fall, join, depth, loop_exit)?;
        let no = self.region(test.jump, join, depth, loop_exit)?;
        let plan = self.choice_arm(fall, join);
        if let Some(value) = plan.shared_fallback(&test.predicate, &yes, &no) {
          return Some(BranchStep::value(join, value));
        }
        return Some(BranchStep::scoped(
          join,
          plan.shared_branch(test.predicate, yes, no),
        ));
      }
    }
    self.lift_lexical_branch(test, bounds, body, offsets)
  }

  fn lift_lexical_branch(
    &mut self,
    mut test: LiftedTest,
    bounds: &RegionBounds,
    body: &mut Vec<Stmt>,
    offsets: &mut BTreeMap<usize, usize>,
  ) -> Option<BranchStep> {
    let (fall, dest, depth, loop_exit) = (
      test.fallthrough(),
      test.jump,
      bounds.depth + 1,
      bounds.loop_exit,
    );
    let arm_jump = if dest > fall
      && self.ins(dest - 1)?.0 == Op::Jmp
      && self.iteration_jump(dest - 1, bounds.loop_exit).is_none()
    {
      Some(bounds.target(self.target(dest - 1)?))
    } else {
      None
    };
    let mut continuation = dest;
    let statement = match arm_jump {
      Some(head) if head <= test.last => {
        let mut setup = body.split_off(*offsets.get(&head)?);
        offsets.retain(|&offset, _| offset < head);
        if has_free_break(&setup) {
          return None;
        }
        self.with_while_label(head, dest - 1, |lift| {
          let mut inner = lift.region(fall, dest - 1, depth, Some(dest))?;
          let scope = lift.conditional_scope(&mut inner, head, dest - 1, dest);
          let mut condition = test.predicate;
          if scope.is_none() && lift.optimization == OptimizationLevel::Roundtrip {
            if let Some(after) = lift.entry_break_continuation(&inner, dest) {
              lift.fold_while_entry_break(
                &mut setup,
                &mut condition,
                &mut inner,
                fall,
                dest,
                after,
              );
            }
          }
          Some(super::loops::while_with_setup(
            setup, condition, inner, scope,
          ))
        })?
      }
      Some(exit) if exit == dest && Some(exit) != loop_exit => {
        // A jump to the next instruction can encode an explicit empty else.
        let saved = self.attempt.checkpoint();
        if let Some((yes, no)) = self.else_arms(fall, dest, exit, depth, loop_exit) {
          Stmt::If(test.predicate, yes, no)
        } else {
          self.attempt.restore(saved);
          Stmt::If(
            test.predicate,
            self.region(fall, dest, depth, loop_exit)?,
            Vec::new(),
          )
        }
      }
      Some(exit) if exit > dest && exit <= bounds.end && Some(exit) != loop_exit => {
        continuation = exit;
        if self.f.code[dest - 1].origin == crate::bytecode::WordOrigin::ReservedClose {
          test.predicate.mark_explicit_skip(dest - 1);
        }
        let (yes, no) = self.else_arms(fall, dest, exit, depth, loop_exit)?;
        Stmt::If(test.predicate, yes, no)
      }
      _ => Stmt::If(
        test.predicate,
        self.region(fall, dest, depth, loop_exit)?,
        Vec::new(),
      ),
    };
    Some(BranchStep::scoped(continuation, statement))
  }

  fn analyze_branch(
    &self,
    tests: RangeInclusive<usize>,
    bounds: &RegionBounds,
    allow_shared: bool,
  ) -> Option<BranchRegion> {
    let mut branch = AnalyzeBranchRegion {
      graph: self.blocks.as_ref()?,
      end: bounds.end,
      loop_exit: bounds.loop_exit,
      allow_shared,
    }
    .analyze((tests, |target| bounds.target(target)))?;
    // A goto to the loop's terminal label can have the same edges
    // as an if/else. Keep the identified goto in the first arm and
    // leave the statements after it in their original scope.
    if let Some(BranchElse::Lexical(otherwise)) = &branch.else_arm {
      if branch.on_jump_copy.is_none()
        && otherwise.start == branch.then_arm.end + 1
        && self
          .iteration_jump(branch.then_arm.end, bounds.loop_exit)
          .is_some()
      {
        branch.then_arm.end = otherwise.start;
        branch.continuation = otherwise.start;
        branch.else_arm = None;
      }
    }
    Some(branch)
  }

  fn raise_test_set(&mut self, pc: usize, bounds: &RegionBounds) -> Option<(Stmt, usize)> {
    let RegionBounds {
      end,
      depth,
      loop_exit,
      ..
    } = *bounds;
    let depth = depth + 1;
    let local_target = |target| bounds.target(target);
    let test = self.test_set_for_lift(pc)?;
    let fall = pc + 2;
    let raw_jump = self.target(pc + 1)?;
    let jump = local_target(raw_jump);
    let copy = test.copy;
    let retain = AnalyzeTestSetBinding.analyze((&*self, pc, jump)).is_some();
    let source = copy_operand(copy, retain);
    let sense = test.jump_on_truthy();
    if jump == fall {
      // A failed copy leaves the previous value in the lower slot.
      // Keep that assignment when a following store reads the slot.
      let destination = if self.optimization == OptimizationLevel::Roundtrip
        && sense.is_some()
        && copy.destination < copy.source
        && self
          .graph
          .lift(jump)
          .is_ok_and(|instruction| matches!(instruction.operation, Operation::Store(_)))
        && self
          .graph
          .at(jump)
          .is_some_and(|instruction| instruction.flow.reads.contains(copy.destination))
      {
        Expr::RetainedLocal(copy.destination)
      } else {
        Expr::Reg(copy.destination)
      };
      let value = match sense {
        Some(truthy) => binary(
          if truthy { "or" } else { "and" },
          source,
          Expr::Reg(copy.destination),
        ),
        None => source,
      };
      return Some((Stmt::assign(vec![destination], vec![value]), jump));
    }
    let condition = match sense {
      Some(true) => negate(source.clone()),
      Some(false) => source.clone(),
      None => Expr::Bool(false),
    };
    if jump > end && Some(jump) == loop_exit {
      let taken = vec![copy_statement(copy, source), Stmt::Break];
      return Some((
        Stmt::If(self.condition(pc, negate(condition)), taken, Vec::new()),
        fall,
      ));
    }
    if jump < fall || jump > end {
      return None;
    }

    let condition = self.condition(pc, condition);
    let allow_shared = self.attempt.graph_budget.is_some();
    if jump == raw_jump {
      if let Some(region) = self.analyze_branch(pc..=pc, bounds, allow_shared) {
        return LiftBranchRegion.apply(BranchInput {
          lift: self,
          region,
          depth,
          loop_exit,
          condition,
          retain_copy_source: retain,
        });
      }
    }

    // Some targets are threaded through an enclosing region. Use its
    // local join and keep the transfer on the edge that takes the jump.
    let join = if allow_shared {
      self
        .forward_join(fall, jump, end, loop_exit, local_target)
        .filter(|&join| !self.cuts_loop(pc, join))
        .unwrap_or(jump)
    } else {
      jump
    };
    let yes = self.region(fall, join, depth, loop_exit)?;
    let mut no = self.region(jump, join, depth, loop_exit)?;
    no.insert(0, copy_statement(copy, source));
    Some((Stmt::If(condition, yes, no), join))
  }

  pub(super) fn test_set_for_lift(&self, pc: usize) -> Option<TestSet> {
    let test = self.graph.test_set(pc)?;
    self
      .blocks
      .as_ref()
      .is_none_or(|blocks| blocks.has_private_test_set_jump(pc))
      .then_some(test)
  }
}

struct LiftBranchRegion;

struct BranchInput<'state, 'code> {
  lift: &'state mut Lift<'code>,
  region: BranchRegion,
  depth: usize,
  loop_exit: Option<usize>,
  condition: Condition,
  retain_copy_source: bool,
}

impl Transform<BranchInput<'_, '_>> for LiftBranchRegion {
  type Output = Option<(Stmt, usize)>;

  fn apply(&self, input: BranchInput<'_, '_>) -> Self::Output {
    let BranchInput {
      lift,
      region,
      depth,
      loop_exit,
      mut condition,
      retain_copy_source,
    } = input;
    let then_end = empty_else_jump_start(lift, &region).unwrap_or(region.then_arm.end);
    // A lexical else normally starts after an ordinary jump. A
    // reserved close proves that the source had an explicit transfer
    // past the following statements instead.
    if lift.optimization == OptimizationLevel::Roundtrip
      && region.on_jump_copy.is_none()
      && matches!(region.else_arm, Some(BranchElse::Lexical(_)))
      && lift
        .f
        .code
        .get(then_end)
        .is_some_and(|word| word.origin == crate::bytecode::WordOrigin::ReservedClose)
    {
      condition.mark_explicit_skip(then_end);
    }
    let then_arm = lift.region(region.then_arm.start, then_end, depth, loop_exit)?;
    // A bare jump supplies no operand slot. A skipped return that
    // builds its own result still identifies the active locals.
    if condition.jump_literal() {
      if let [ret @ Stmt::Return { .. }] = then_arm.as_slice() {
        if let Some(base) = crate::simplify::operand_frame_base(ret) {
          super::guards::reserve_condition_inputs(&mut condition.expr, base);
        }
      }
    }
    // Only a shared edge proves that the fallback is one expression.
    // A lexical else can contain a separately compiled copy of it.
    let shared =
      matches!(region.else_arm, Some(BranchElse::Shared(_))) && region.on_jump_copy.is_none();
    let mut else_arm = match region.else_arm {
      Some(BranchElse::Lexical(_)) if then_end < region.then_arm.end => {
        let arms = (then_end..region.then_arm.end)
          .map(|_| (Condition::synthetic(Expr::Bool(true)), Vec::new()))
          .collect();
        vec![Stmt::ElseIf(arms, vec![Stmt::Empty])]
      }
      Some(BranchElse::Lexical(arm)) if arm.is_empty() => vec![Stmt::Empty],
      Some(BranchElse::Lexical(arm)) => lift.else_region(arm.start, arm.end, depth, loop_exit)?,
      Some(BranchElse::Shared(arm)) => lift.region(arm.start, arm.end, depth, loop_exit)?,
      None => Vec::new(),
    };
    if let Some(copy) = region.on_jump_copy {
      else_arm.insert(
        0,
        copy_statement(copy, copy_operand(copy, retain_copy_source)),
      );
    }
    if shared {
      let plan = lift.choice_arm(region.then_arm.start, region.continuation);
      if let Some(value) = plan.shared_fallback(&condition.expr, &then_arm, &else_arm) {
        return Some((value, region.continuation));
      }
      return Some((
        plan.shared_branch(condition, then_arm, else_arm),
        region.continuation,
      ));
    }
    Some((Stmt::If(condition, then_arm, else_arm), region.continuation))
  }
}

fn empty_else_jump_start(lift: &Lift<'_>, region: &BranchRegion) -> Option<usize> {
  let Some(BranchElse::Lexical(otherwise)) = &region.else_arm else {
    return None;
  };
  let end = region.then_arm.end;
  let join = region.continuation;
  if lift.optimization != OptimizationLevel::Roundtrip
    || region.on_jump_copy.is_some()
    || !otherwise.is_empty()
    || end + 1 != join
    || lift.plain_jump_target(end) != Some(join)
  {
    return None;
  }
  // The compiler threads the failed test past empty constant arms but
  // retains their unconditional jumps. Don't consume a jump paired with
  // a test or an iterator, which still controls the preceding arm.
  let first = (region.then_arm.start..end)
    .rev()
    .take_while(|&pc| {
      lift.plain_jump_target(pc) == Some(join)
        && !matches!(
          lift.ins(pc.saturating_sub(1)),
          Some((
            Op::Eq | Op::Lt | Op::Le | Op::Test | Op::TestSet | Op::TForLoop,
            ..
          ))
        )
    })
    .last()?;
  ((first == region.then_arm.start || !lift.cuts_loop(region.then_arm.start, first))
    && !lift.has_external_entry(first, join))
  .then_some(first)
}

fn copy_operand(copy: RegisterCopy, retain: bool) -> Expr {
  if retain {
    Expr::RetainedLocal(copy.source)
  } else {
    Expr::Reg(copy.source)
  }
}

fn copy_statement(copy: RegisterCopy, value: Expr) -> Stmt {
  Stmt::assign(vec![Expr::Reg(copy.destination)], vec![value])
}
