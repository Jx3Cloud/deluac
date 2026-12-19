//! Raise recovered loop regions into statements.
mod single_pass;

use super::condition::InlinedTest;
use super::guards::{self, raise_guard, MAX_GUARD_SETUP};
use super::lowering::{
  LowerRegion, LowerRetainedRange, RegionBounds, RegionInput, RegionOutput, RetainDeadBlock,
};
use super::{
  has_free_break, negate, regs, retained_repeat_test_base, Condition, ConditionalScope, Expr,
  IterationCaptures, IterationLabel, Lift, OptimizationLevel, Stmt,
};
use crate::bytecode::{Op, Operation};
use crate::dialect::GotoMode;

use crate::pass::Transform;
use crate::registers::{range, Registers};
use crate::structure::{
  GuardExpr, IteratorKind, IteratorRegion, LoopRegion, RepeatExit, RepeatRegion, WhileRegion,
};
use std::{collections::BTreeMap, ops::Range};

pub(super) enum LoopEntry {
  Lifted {
    statement: Stmt,
    continuation: usize,
  },
  Walk {
    remember_head: bool,
  },
}

pub(super) struct LiftLoopEntry;

pub(super) struct LoopEntryInput<'state, 'code> {
  pub lift: &'state mut Lift<'code>,
  pub head: usize,
  pub bounds: &'state RegionBounds,
  pub waiting_for_open_values: bool,
}

impl Transform<LoopEntryInput<'_, '_>> for LiftLoopEntry {
  type Output = Option<LoopEntry>;

  fn apply(&self, input: LoopEntryInput<'_, '_>) -> Self::Output {
    let LoopEntryInput {
      lift,
      head,
      bounds,
      waiting_for_open_values,
    } = input;
    let RegionBounds { end, depth, .. } = *bounds;
    // The compiler may send a branch straight to the enclosing while
    // header. Keep the remaining arms in the same iteration and scope.
    let threaded =
      lift.recover_threaded_headers() && head == bounds.start && bounds.target(head) == end;
    if !waiting_for_open_values {
      if let Some((statement, continuation)) = lift.raise_loop_at(head, end, depth + 1, threaded) {
        return Some(LoopEntry::Lifted {
          statement,
          continuation,
        });
      }
    }
    let latch = lift.loop_headers().get(&head).copied();
    if !waiting_for_open_values && lift.attempt.graph_budget.is_some() {
      // A for loop and an inner while can share their first instruction.
      // The header map stores the outer latch, beyond this body's range.
      let latch = if latch.is_some_and(|outer| outer >= end)
        && matches!(lift.ins(end), Some((Op::ForLoop | Op::TForLoop, ..)))
      {
        lift.loop_latch(head, end).or(latch)
      } else {
        latch
      };
      if let Some(latch) = latch.filter(|&latch| latch < end && lift.is_jump(latch)) {
        let continuation = latch + 1;
        if lift.unconditional_back_edge(latch) == Some(head) {
          let statement = lift.with_while_label(head, latch, |lift| {
            lift.lift_while_latch(head, latch, depth)
          })?;
          return Some(LoopEntry::Lifted {
            statement,
            continuation,
          });
        }
        if latch > head && lift.has_latch_test(latch) {
          let statement = lift.lift_repeat_latch(head, latch, depth)?;
          return Some(LoopEntry::Lifted {
            statement,
            continuation,
          });
        }
      }
    }
    Some(LoopEntry::Walk {
      remember_head: !threaded && latch.is_some(),
    })
  }
}

struct LiftLoopRegion;

impl Transform<(&mut Lift<'_>, LoopRegion, usize)> for LiftLoopRegion {
  type Output = Option<Stmt>;

  fn apply(&self, (lift, region, depth): (&mut Lift<'_>, LoopRegion, usize)) -> Self::Output {
    lift.try_lower(|lift| match region {
      LoopRegion::Iterator(region) => lift.raise_iterator(region, depth),
      LoopRegion::Repeat(region) => lift.raise_repeat(region, depth),
      LoopRegion::While(region) => lift.with_while_label(region.entry, region.latch, |lift| {
        lift.raise_while(region, depth)
      }),
    })
  }
}

struct FoldSharedLoopBreak<'a> {
  plan: crate::simplify::PlanChoiceArm<'a>,
  continue_live: Registers,
  has_body_setup: bool,
}

impl Transform<(&mut Vec<Stmt>, &mut Condition, &mut Vec<Stmt>)> for FoldSharedLoopBreak<'_> {
  type Output = ();

  fn apply(&self, (setup, condition, body): (&mut Vec<Stmt>, &mut Condition, &mut Vec<Stmt>)) {
    let Some(index) = body.iter().position(|stmt| !matches!(stmt, Stmt::Set(..))) else {
      return;
    };
    if index != 0
      && (!self.has_body_setup || self.plan.optimization != OptimizationLevel::Roundtrip)
    {
      return;
    }
    let Stmt::If(test, yes, no) = &body[index] else {
      return;
    };
    if !matches!(yes.as_slice(), [Stmt::Break]) || !no.is_empty() {
      return;
    }
    // A call that supplies the second test must stay lazy. Keep it as
    // a statement if either successor can still observe its result.
    let Some(stop) = self.plan.fold_guard_setup(
      &body[..index],
      test,
      self.plan.live | self.continue_live,
      crate::simplify::captures(&body[index + 1..]),
    ) else {
      return;
    };
    let entry = std::mem::replace(condition, Condition::synthetic(Expr::Bool(true)));
    let stop = entry.map_expr(guards::invert_guard).or(stop);
    // The original entry operand still runs once per iteration.
    // Keep its producers next to their consumer when the test moves.
    let guard = Stmt::If(stop, vec![Stmt::Break], Vec::new());
    body.splice(..=index, setup.drain(..).chain([guard]));
  }
}

impl Lift<'_> {
  pub(super) fn fold_iterator_before_capture(
    &self,
    head: usize,
    end: usize,
    setup: &mut Vec<Stmt>,
    iterator: &mut Stmt,
  ) -> Option<()> {
    let Stmt::Each(first, _, inputs, body, _) = iterator else {
      return None;
    };
    let layout = self.f.compiler.loops;
    let base = first.checked_sub(layout.generic_index)?;
    let call = head.checked_sub(1)?;
    let slots = range(base, base + layout.generic_inputs);
    // A later closure can reserve the same slots after the loop has exited.
    if self.optimization != OptimizationLevel::Roundtrip
      || self.all_captures & slots == Registers::EMPTY
      || (self.live_at(end) | self.captured_at(head)) & slots != Registers::EMPTY
      || !matches!(self.ins(call), Some((Op::Call, callee, _, results, _)) if callee == base && results==layout.generic_inputs+1)
      || self.has_external_entry(call, head + 1)
      || body
        .iter()
        .any(|stmt| stmt.free_registers() & slots & Registers::below(*first) != Registers::EMPTY)
    {
      return None;
    }
    let init @ Stmt::Set(_, values) = setup.last()? else {
      return None;
    };
    let [value @ (Expr::Call(..) | Expr::Method(..))] = values.as_slice() else {
      return None;
    };
    if init.local_initializer() != Some(slots) {
      return None;
    }
    *inputs = vec![Expr::Spread(Box::new(value.clone()))];
    setup.pop();
    Some(())
  }

  // A goto to a terminal label in a while body has been threaded
  // through the latch to the next condition. When an else arm follows,
  // both the goto and the jump over the else lead to that same head.
  pub(super) fn doubled_back_edge(&self, pc: usize, head: usize) -> bool {
    self.unconditional_back_edge(pc) == Some(head)
      && self.unconditional_back_edge(pc + 1) == Some(head)
  }

  // Generic for closes its own control frame after TFORLOOP. That
  // CLOSE belongs to the iterator even if a jump immediately follows.
  pub(super) fn transfer_close(&self, pc: usize) -> Option<usize> {
    let (Op::Close, base, ..) = self.ins(pc.checked_sub(1)?)? else {
      return None;
    };
    (pc < 3 || self.f.code[pc - 3].op != Op::TForLoop).then_some(base)
  }

  // A transfer to the next iteration can leave a second jump over
  // the else arm. Its destination is the arm join inside this loop.
  fn arm_join_after(&self, pc: usize, end: usize) -> Option<usize> {
    if pc == 0 || self.f.code[pc - 1].op.is_test() {
      return None;
    }
    self
      .plain_jump_target(pc + 1)
      .filter(|&join| join > pc + 2 && join < end)
  }

  pub(super) fn with_while_label(
    &mut self,
    head: usize,
    latch: usize,
    lift: impl FnOnce(&mut Self) -> Option<Stmt>,
  ) -> Option<Stmt> {
    if self.optimization != OptimizationLevel::Roundtrip || !self.f.language.goto_keyword {
      return lift(self);
    }
    // An early back edge that closes a register range without captures
    // crosses declarations on its way to a label before the loop test.
    // A forward goto to the foot of the loop would omit that close.
    let mut label = IterationLabel::new(head, self.live_at(head) & !self.attempt.hidden_slots);
    let mut backward = false;
    let mut has_transfer = false;
    for pc in head..latch {
      if self.plain_jump_target(pc) != Some(head) {
        continue;
      }
      if self
        .transfer_close(pc)
        .is_some_and(|base| self.captured_at(pc - 1) & !Registers::below(base) == Registers::EMPTY)
      {
        backward = true;
        break;
      }
      if self.f.compiler.gotos == GotoMode::SeparateJump
        && pc > head
        && self.plain_jump_target(pc - 1) == Some(pc + 1)
      {
        label.last_guarded_jump = Some(pc);
      }
      label.arm_join = label.arm_join.max(self.arm_join_after(pc, latch));
      has_transfer |= self.scope_exit(pc).is_some()
        || label.arm_join.is_some()
        || self.f.code[pc].origin == crate::bytecode::WordOrigin::ReservedClose
        || self.attempt.labels.is_some()
        || pc + 1 < latch && self.doubled_back_edge(pc, head);
    }
    // A goto can land at the loop's lexical CLOSE. Its implicit
    // reads belong to this iteration, not the next. Lua 5.5 can
    // additionally replace its reserved close with a physical one.
    if !backward && head < latch && matches!(self.ins(latch - 1), Some((Op::Close, ..))) {
      let mut target = latch - 1;
      while target > head && matches!(self.ins(target - 1), Some((Op::Close, ..))) {
        target -= 1;
      }
      if let Some((Op::Close, base, ..)) = self.ins(target) {
        if (head..target).any(|pc| {
          self.plain_jump_target(pc) == Some(target)
            && (self.scope_exit(pc).is_some()
              || self.arm_join_after(pc, target).is_some()
              || self.skips_capture(pc, target)
              || self.f.code[pc].origin == crate::bytecode::WordOrigin::ReservedClose
              || self.f.compiler.gotos == GotoMode::ReservedClose
                && self.transfer_close(pc) == Some(base))
        }) {
          label = IterationLabel::new(
            target,
            self.live_at(target) & Registers::below(base) & !self.attempt.hidden_slots,
          );
          has_transfer = true;
        }
      }
    }
    if !backward && !has_transfer && label.last_guarded_jump.is_none() {
      return lift(self);
    }
    self.attempt.iteration_labels.push(label);
    let result = lift(self);
    self.attempt.iteration_labels.pop();
    let mut statement = result?;
    let Stmt::While(setup, _, body, _) = &mut statement else {
      return None;
    };
    if backward {
      setup.insert(0, Stmt::Label(head));
    } else if Self::uses_iteration_label(body, label.target)
      || Self::uses_iteration_label(setup, label.target)
    {
      body.push(Stmt::Label(label.target));
    }
    Some(statement)
  }

  fn lift_while_latch(&mut self, head: usize, latch: usize, depth: usize) -> Option<Stmt> {
    let exit = latch + 1;
    let mut body = self.region(head, latch, depth + 1, Some(exit))?;
    if let [Stmt::Repeat(repeated, _, None, _), tail @ ..] = &body[..] {
      // A test and the outer latch can both jump to the same head.
      // If the return consumes fresh iteration locals, keep it inside
      // the guard where those declarations are still in scope.
      if matches!(tail.last(), Some(Stmt::Return { .. })) && !has_free_break(repeated) {
        let live =
          crate::simplify::before(tail, Registers::EMPTY, Registers::EMPTY) & !self.live_at(head);
        if repeated
          .iter()
          .filter_map(Stmt::local_initializer)
          .any(|slots| slots & live != Registers::EMPTY)
        {
          let Stmt::Repeat(mut prefix, condition, ..) = body.remove(0) else {
            unreachable!()
          };
          prefix.push(Stmt::If(condition, body, Vec::new()));
          body = prefix;
        }
      }
    }
    self.fold_nested_exit_test(&mut body, exit);
    let scope = self.conditional_scope(&mut body, head, latch, exit);
    let preserve_jumps = self.optimization == OptimizationLevel::Roundtrip
      || scope.as_ref().is_some_and(|scope| scope.closes_after_test);
    // Earlier terms can skip the whole break arm. Its final test
    // distinguishes a separate break jump from a while condition.
    let entry_break = |guard: &Condition| {
      preserve_jumps
        && guard.last_test().is_some_and(|test| {
          let at_tail = test + 3 == latch && self.target(test + 1) == Some(head);
          (at_tail || self.target(test + 1) == Some(test + 3))
            && self.is_jump(test + 2)
            && (self.target(test + 2) == Some(exit)
              || (at_tail && self.forwarded_latch_break(latch)))
        })
    };
    Some(while_loop(body, scope, entry_break))
  }

  // A disjunctive while header can contain a short-circuit value in
  // the second term. Join the tests once every intervening instruction
  // has been accounted for as an operand of the inner break.
  fn fold_nested_exit_test(&self, body: &mut [Stmt], exit: usize) -> Option<()> {
    let index = body.iter().position(|s| !matches!(s, Stmt::Set(..)))?;
    let (guard, rest) = body[index..].split_first_mut()?;
    let Stmt::If(first, yes, no) = guard else {
      return None;
    };
    let [setup @ .., Stmt::If(last, stop, otherwise)] = yes.as_slice() else {
      return None;
    };
    if setup.is_empty()
      || !no.is_empty()
      || !otherwise.is_empty()
      || !matches!(stop.as_slice(), [Stmt::Break])
    {
      return None;
    }
    let start = first.last_test()? + 2;
    let after = last.last_test()? + 2;
    if self.target(start - 1) != Some(after) || self.target(after - 1) != Some(exit) {
      return None;
    }
    let plan = self.choice_arm(start, exit);
    let test = plan.fold_guard_setup(
      setup,
      last,
      self.live_at(after) | plan.live,
      crate::simplify::captures(rest),
    )?;
    *first = first.clone().and(test);
    *yes = vec![Stmt::Break];
    Some(())
  }

  // Lua versions that emit a separate jump for break can still jump
  // straight from an early until test to the exit. A fallback lift of
  // the latch sees that edge as an if/break. Rejoin it with the final
  // test only when the intervening instructions supply its operands.
  fn repeat_exit_guard(
    &self,
    body: &[Stmt],
    condition: &Condition,
    head: usize,
    exit: usize,
  ) -> Option<(usize, Condition)> {
    if self.optimization != OptimizationLevel::Roundtrip
      || self.f.compiler.breaks != crate::dialect::BreakMode::SeparateJump
    {
      return None;
    }
    let index = body.iter().rposition(|s| !matches!(s, Stmt::Set(..)))?;
    let Stmt::If(guard, yes, no) = &body[index] else {
      return None;
    };
    if !matches!(yes.as_slice(), [Stmt::Break])
      || !no.is_empty()
      || !self
        .exit_targets(exit)
        .contains(&self.plain_jump_target(guard.last_test()? + 1)?)
    {
      return None;
    }
    let tail = self.choice_arm(head, exit).fold_guard_setup(
      &body[index + 1..],
      condition,
      self.live_at(head) | self.live_at(exit),
      crate::simplify::captures(body),
    )?;
    Some((index, guard.clone().or(tail)))
  }

  fn lift_repeat_latch(&mut self, head: usize, latch: usize, depth: usize) -> Option<Stmt> {
    let exit = latch + 1;
    let mut condition = self.condition(latch - 1, self.predicate(latch - 1)?);
    let RegionOutput {
      statements: mut body,
      continuation: after,
    } = LowerRegion.apply(RegionInput {
      lift: self,
      start: head,
      end: latch - 1,
      depth: depth + 1,
      loop_exit: Some(exit),
    })?;
    if self.optimization == OptimizationLevel::Roundtrip
      && after < latch - 1
      && matches!(body.last(), Some(Stmt::Return { .. } | Stmt::Break))
    {
      if let Some(repeated) =
        self.loop_after_terminal(&mut body, 0, head, after..after, latch, depth)
      {
        return Some(repeated);
      }
    }
    RetainDeadBlock {
      next: after,
      end: latch - 1,
      depth: depth + 1,
      loop_exit: Some(exit),
    }
    .apply((self, &mut body));
    if let Some((index, combined)) = self.repeat_exit_guard(&body, &condition, head, exit) {
      body.truncate(index);
      condition = combined;
    }
    self.label_repeat_test(&mut body, latch - 1);
    let scope = self.conditional_scope(&mut body, head, latch - 1, exit);
    let base = retained_repeat_test_base(&condition);
    Some(Stmt::Repeat(body, condition, scope, base))
  }

  pub(super) fn recover_terminal_loops(
    &mut self,
    body: &mut Vec<Stmt>,
    heads: &mut BTreeMap<usize, usize>,
    terminal_end: usize,
    bounds: &RegionBounds,
  ) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let mut continuation = terminal_end;
    while !heads.is_empty() {
      let Some((head, exit, repeated)) =
        self.try_terminal_latches(body, heads, terminal_end..continuation, bounds)
      else {
        break;
      };
      body.push(repeated);
      heads.retain(|&entry, _| entry <= head);
      continuation = exit;
      if self.has_edge(head..terminal_end, exit..self.f.code.len()) {
        break;
      }
    }
    (continuation > terminal_end).then_some(continuation)
  }

  fn try_terminal_latches(
    &mut self,
    body: &mut Vec<Stmt>,
    heads: &BTreeMap<usize, usize>,
    hidden: Range<usize>,
    bounds: &RegionBounds,
  ) -> Option<(usize, usize, Stmt)> {
    // An outer while may share the repeat's entry. Try the tested latches
    // first so the repeat can finish its own lexical scope at the test.
    let (tested, unconditional): (Vec<_>, Vec<_>) = (hidden.end..bounds.end)
      .rev()
      .filter_map(|pc| {
        let instruction = self.graph.lift(pc).ok()?;
        if !matches!(instruction.operation, Operation::Jump) {
          return None;
        }
        let head = instruction.exit.jump()?;
        Some((head, pc, *heads.get(&head)?))
      })
      .partition(|&(_, latch, _)| self.has_latch_test(latch));
    tested
      .into_iter()
      .chain(unconditional)
      .find_map(|(head, latch, index)| {
        let statement =
          self.loop_after_terminal(body, index, head, hidden.clone(), latch, bounds.depth)?;
        Some((head, latch + 1, statement))
      })
  }

  fn is_jump(&self, pc: usize) -> bool {
    self
      .graph
      .lift(pc)
      .is_ok_and(|i| matches!(i.operation, Operation::Jump))
  }

  fn has_latch_test(&self, latch: usize) -> bool {
    latch.checked_sub(1).is_some_and(|test| {
      self
        .graph
        .lift(test)
        .is_ok_and(|i| matches!(i.operation, Operation::Test(_)))
    })
  }

  fn raise_loop_at(
    &mut self,
    entry: usize,
    end: usize,
    depth: usize,
    threaded: bool,
  ) -> Option<(Stmt, usize)> {
    if let Some(repeat) = self.literal_repeat(entry, end, depth) {
      return Some(repeat);
    }
    if let Some(latch) = self.retained_while_latch(entry, end) {
      if let Some(stmt) = self.try_lower(|lift| {
        lift.with_while_label(entry, latch, |lift| {
          lift.lift_while_latch(entry, latch, depth)
        })
      }) {
        return Some((stmt, latch + 1));
      }
    }
    if let Some(latch) = self.shared_header_latch(entry, end) {
      if let Some(stmt) = self.try_lower(|lift| {
        lift.with_while_label(entry, latch, |lift| {
          lift.lift_while_latch(entry, latch, depth)
        })
      }) {
        return Some((stmt, latch + 1));
      }
    }
    let count = self.loop_regions.get(&entry)?.len();
    for index in 0..count {
      let plan = &self.loop_regions[&entry][index];
      let continuation = plan.continuation();
      if threaded && !self.separate_inner_repeat(plan, end) {
        continue;
      }
      if continuation <= end {
        let plan = plan.clone();
        if let Some(stmt) = LiftLoopRegion.apply((self, plan, depth)) {
          return Some((stmt, continuation));
        }
      }
    }
    None
  }

  // Two nested while loops can have the same header. An exit from
  // the inner loop must reach the word after its latch. Require a
  // second exit there or a test that skips a dedicated break jump.
  fn shared_header_latch(&self, head: usize, end: usize) -> Option<usize> {
    if self.unconditional_back_edge(end) != Some(head) {
      return None;
    }
    (head + 2..end).rev().find(|&pc| {
      let exit = pc + 1;
      self.unconditional_back_edge(pc) == Some(head)
        && self.has_edge(head..pc - 1, exit..exit + 1)
        && (self.plain_jump_target(pc - 1) == Some(exit)
          || self.f.compiler.breaks == crate::dialect::BreakMode::SeparateJump
            && (head + 2..pc - 1).any(|at| {
              self.plain_jump_target(at) == Some(exit)
                && self.plain_jump_target(at - 1) == Some(at + 1)
                && self.f.code[at - 2].op.is_test()
            }))
        && !self.has_edge(head..pc, exit + 1..self.f.code.len())
        && !self.has_external_entry(head, exit)
    })
  }

  // An inner repeat sharing this header needs a distinct break before
  // its condition. A short-circuit jump into the last arm of a while
  // can otherwise look like the exit of a repeat. A trailing return
  // cannot restart the loop, so a test there can be a direct break.
  fn separate_inner_repeat(&self, plan: &LoopRegion, end: usize) -> bool {
    let LoopRegion::Repeat(region) = plan else {
      return false;
    };
    let exit = region.continuation;
    // A bare return inside the loop still counts the locals introduced
    // at the shared header. Ending a repeat before it would free them.
    if exit + 1 == end
      && self.f.compiler.final_local_count
      && matches!(self.ins(exit), Some((Op::Return,first,1,..))
          if self.f.initial_write_base(region.entry).is_some_and(|base| base<first))
    {
      return false;
    }
    let returns = self.ends_in_return(end);
    exit < end
      && self.has_edge(
        (region.entry..exit.saturating_sub(2)).filter(|&pc| returns || !self.has_latch_test(pc)),
        exit..exit + 1,
      )
  }

  fn ends_in_return(&self, end: usize) -> bool {
    self.optimization == OptimizationLevel::Roundtrip
      && end.checked_sub(1).is_some_and(|pc| {
        self
          .graph
          .lift(pc)
          .is_ok_and(|i| matches!(i.operation, Operation::Return(_)))
      })
  }

  // In readable mode prefer a direct loop, especially a repeat-until.
  // If that fails, the bounded retry can use the outer back edge to
  // recover branches that jump straight to the shared loop header.
  fn recover_threaded_headers(&self) -> bool {
    self.optimization == OptimizationLevel::Roundtrip || self.attempt.threaded_loops
  }

  // A loop with multiple back edges can be planned as a smaller loop
  // ending at the first arm. Prefer a complete pre-test loop when the
  // graph has one, unless it drops a terminal break or return.
  pub(super) fn threaded_latch(&self, head: usize, latch: usize) -> bool {
    if !self.recover_threaded_headers() || latch <= head + 1 {
      return false;
    }
    let exit = latch + 1;
    // Without a shorter loop plan a jump after a terminal statement
    // may be unreachable code from a genuine nested repeat.
    let shorter = self
      .loop_regions
      .get(&head)
      .is_some_and(|regions| regions.iter().all(|r| r.continuation() < exit));
    let tail_break =
      self.plain_jump_target(latch - 1) == Some(exit) || self.forwarded_latch_break(latch);
    if !shorter && !self.ends_in_return(latch) && !tail_break {
      return false;
    }
    (head + 1..latch - 1)
      .rev()
      .any(|jump| self.target(jump) == Some(head) && self.is_jump(jump))
  }

  // A loop ending an if arm has a jump over the else after its latch.
  // Lua can thread a break straight to that same destination.
  pub(super) fn forwarded_latch_break(&self, latch: usize) -> bool {
    latch > 0
      && self
        .plain_jump_target(latch + 1)
        .is_some_and(|join| join > latch + 1 && self.plain_jump_target(latch - 1) == Some(join))
  }

  // An iterator may share its first instruction with a nested loop
  // whose exit is the iterator's next step.
  fn loop_latch(&self, head: usize, end: usize) -> Option<usize> {
    let outer = *self.loop_headers().get(&head)?;
    let latch = outer.min(end.checked_sub(1)?);
    (self.unconditional_back_edge(latch) == Some(head)).then_some(latch)
  }

  fn retained_while_latch(&self, head: usize, end: usize) -> Option<usize> {
    let latch = self.loop_latch(head, end)?;
    // A literal false disjunct can leave a separate exit immediately
    // after the last test. Even after RETURN, the backward jump still
    // identifies the body as a loop.
    let retained = self.optimization == OptimizationLevel::Roundtrip
      && self.f.compiler.may_jump_on_true_literal
      && self.ends_in_return(latch)
      && (head + 2..latch).any(|exit| {
        self.plain_jump_target(exit) == Some(latch + 1)
          && self.plain_jump_target(exit - 1) == Some(exit + 1)
          && self.f.code[exit - 2].op.is_test()
      });
    ((retained || self.threaded_latch(head, latch)) && !self.has_external_entry(head, latch + 1))
      .then_some(latch)
  }

  pub(super) fn iterator_continuation(&self, entry: usize) -> Option<usize> {
    self
      .loop_regions
      .get(&entry)?
      .iter()
      .find_map(|region| match region {
        LoopRegion::Iterator(iterator) => Some(iterator.continuation),
        _ => None,
      })
  }

  fn labeled_loop_block(
    &mut self,
    body: Range<usize>,
    depth: usize,
    exit: usize,
  ) -> Option<Vec<Stmt>> {
    if self.optimization != OptimizationLevel::Roundtrip || self.all_captures == Registers::EMPTY {
      return None;
    }
    let (target, mut after, base, at_join) = self
      .capture_flow()
      .transfers_in(body.clone(), exit)
      .find_map(|(pc, scope)| {
      let target = self.plain_jump_target(pc)?;
      // Keep the real CLOSE on fallthrough whenever a heap cell
      // could need rebinding before the next iteration.
      let closes = !matches!(self.ins(target), Some((Op::Close, base, ..))
            if self.attempt.possible_cells & !Registers::below(base) != Registers::EMPTY)
        && (scope.physical_pc == target
          || self
            .transfer_close(pc)
            .is_some_and(|base| self.closes_at_terminal_label(pc, base)));
      let after = target + usize::from(closes);
      (target > pc
        && after <= body.end
        && self.active_iteration_label(target).is_none()
        && !self.has_label(target))
      .then_some((
        target,
        after,
        scope.base,
        target == scope.lexical_pc + 1 && self.transfer_close(pc) == Some(scope.base),
      ))
    })?;
    // A terminal label can have one CLOSE for its jump and a
    // second for the enclosing block immediately before until.
    // Keep them together if no path enters between the two.
    let mut boundary = match self.ins(target) {
      Some((Op::Close, first, ..)) => Some(first),
      _ => None,
    };
    if !at_join && after > target && after + 1 == body.end {
      if let Some((Op::Close, first, ..)) = self.ins(after) {
        if !self.has_external_entry(target, body.end)
          && self.attempt.possible_cells & !Registers::below(first) == Registers::EMPTY
          && self.captured_at(body.start) & !Registers::below(first) == Registers::EMPTY
        {
          boundary = boundary.map(|level| level.min(first));
          after += 1;
        }
      }
    }
    let live = self.live_at(after) & Registers::below(base) & !self.attempt.hidden_slots;
    self
      .attempt
      .iteration_labels
      .push(IterationLabel::new(target, live));
    let prefix = self.region(body.start, target, depth, Some(exit));
    self.attempt.iteration_labels.pop();
    let mut result = prefix?;
    let transfer = result.iter().position(|stmt| {
      Stmt::any_in(
        std::slice::from_ref(stmt),
        |stmt| matches!(stmt, Stmt::Goto { label, .. } if *label == target),
      )
    })?;
    if at_join {
      // Both paths close the same bindings immediately before the join.
      result.push(Stmt::Label(target));
    } else {
      // A terminal label ends its block. Initializers whose values survive
      // the label must stay in the surrounding loop, before the block.
      let start = result[..transfer]
        .iter()
        .rposition(|stmt| {
          stmt
            .local_initializer()
            .is_some_and(|slots| slots & live != Registers::EMPTY)
        })
        .map_or(0, |index| index + 1);
      let mut block = result.split_off(start);
      // The terminal label consumes the physical CLOSE. Retain the
      // boundary for locals first captured in this block.
      if let Some(close_base) = boundary {
        let slots = crate::simplify::captures(&block)
          & !Registers::below(close_base)
          & !self.captured_at(body.start);
        if slots != Registers::EMPTY {
          block.push(Stmt::Close {
            slots: Registers::EMPTY,
            pc: target,
            base: close_base,
            live_after: live,
            kind: super::CloseKind::Scope(slots),
          });
        }
      }
      result.push(Stmt::Locals(
        Registers::EMPTY,
        block,
        super::LocalScopeEnd::Label(target),
      ));
    }
    result.extend(self.region(after, body.end, depth, Some(exit))?);
    Some(result)
  }

  // A nested loop's break can share this label's destination. Only
  // emit a label when an actual goto survived lowering that loop.
  fn uses_iteration_label(body: &[Stmt], target: usize) -> bool {
    Stmt::any_in(
      body,
      |s| matches!(s, Stmt::Goto { label, .. } if *label == target),
    )
  }

  fn iteration_label(&self, region: &IteratorRegion, locals: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip || !self.f.language.goto_keyword {
      return None;
    }
    let end = region.body.end;
    region.body.clone().find_map(|pc| {
      let target = self.transfer_target(pc)?;
      // Locals in the body and the iterator variables can each
      // require a close at the terminal label.
      if target > end || target <= pc || !(target..end).all(|at| self.f.code[at].op == Op::Close) {
        return None;
      }
      // A captured repeat-until-true nested inside the loop has an
      // unreachable latch. Its breaks are not iterator transfers.
      if let Some(head) = target
        .checked_sub(1)
        .and_then(|pc| self.unconditional_back_edge(pc))
      {
        if head >= region.body.start && self.literal_repeat_latch(head, target) == Some(target - 1)
        {
          return None;
        }
      }
      // A jump over this jump distinguishes a conditional goto from
      // a branch that merely finishes at the loop's lexical close.
      let separate = self.f.compiler.gotos == GotoMode::SeparateJump
        && pc > region.body.start
        && !matches!(self.ins(pc + 1), Some((Op::LoadBool, _, _, 1, _)))
        && self.plain_jump_target(pc - 1).is_some_and(|to| {
          to == pc + 1 || to == pc + 2 && self.plain_jump_target(pc + 1).is_some()
            // The last test in an arm can skip the goto and the else.
            // Its failed edge is threaded through the else separator.
            || to > pc + 2 && self.plain_jump_target(pc + 1) == Some(to)
        });
      let skips_close = pc >= region.body.start + 2
        && matches!(self.ins(pc - 1), Some((Op::Close, ..)))
        && self.plain_jump_target(pc - 2) == Some(pc + 1);
      (self.scope_exit(pc).is_some()
        || self.arm_join_after(pc, target).is_some()
        || self.skips_capture(pc, target)
          && matches!(self.ins(target), Some((Op::Close, base, ..)) if base == locals)
        || self.f.code[pc].origin == crate::bytecode::WordOrigin::ReservedClose
        || self
          .transfer_close(pc)
          .is_some_and(|base| self.closes_at_terminal_label(pc, base))
        || self.f.language.closing_variables
          && (separate && self.transfer_close(target).is_none() || skips_close)
        || self.attempt.labels.is_some()
          && target > pc + 1
          && (self.f.compiler.gotos.can_omit_close()
            || pc > region.body.start && matches!(self.ins(pc - 1), Some((Op::Close, ..)))))
      .then_some(target)
    })
  }

  // The first test of a disjunction can jump directly to a terminal
  // label while the second skips a separate goto. Keep the remaining
  // statements outside the test so their locals extend to the label.
  fn fold_iteration_guard(&self, body: &mut Vec<Stmt>, label: usize) -> Option<()> {
    let index = body
      .iter()
      .rposition(|s| !matches!(s, Stmt::Close { .. }))?;
    let Stmt::If(first, yes, no) = &mut body[index] else {
      return None;
    };
    if !no.is_empty() || self.target(first.last_test()? + 1) != Some(label) {
      return None;
    }
    let next = yes.iter().position(|s| !matches!(s, Stmt::Set(..)))?;
    let Stmt::If(second, stop, otherwise) = &yes[next] else {
      return None;
    };
    if !matches!(stop.as_slice(), [Stmt::Goto { label: at, .. }] if *at == label)
      || !otherwise.is_empty()
      || next + 1 == yes.len()
    {
      return None;
    }
    let start = first.last_test()? + 2;
    let after = second.last_test()? + 3;
    if self.plain_jump_target(after - 2) != Some(after)
      || self.plain_jump_target(after - 1) != Some(label)
    {
      return None;
    }
    let plan = self.choice_arm(start, label);
    let mut live = self.live_at(after) | plan.live;
    let mut captures = crate::simplify::captures(&yes[next + 1..]);
    // A jump to the loop body's CLOSE skips declarations that can
    // reuse the second test's temporary. A jump past a closer inner
    // scope must keep those declarations inside their original arm.
    if self.skips_capture(after - 1, label)
      || matches!(self.ins(label), Some((Op::Close, ..))) && self.transfer_close(label).is_none()
    {
      live = self.live_at(after) | self.live_at(after - 1);
      captures &= self.live_at(after);
    }
    let test = plan.fold_guard_setup(&yes[..next], second, live, captures)?;
    *first = first.clone().map_expr(guards::invert_guard).or(test);
    let tail = yes.split_off(next + 1);
    let Some(Stmt::If(_, stop, _)) = yes.pop() else {
      unreachable!()
    };
    *yes = stop;
    body.splice(index + 1..index + 1, tail);
    Some(())
  }

  fn raise_iterator(&mut self, region: IteratorRegion, depth: usize) -> Option<Stmt> {
    let layout = self.f.compiler.loops;
    let (offset, input_count, count) = match region.kind {
      IteratorKind::Numeric => (layout.numeric_index, 3, 1),
      IteratorKind::Generic { count } => (layout.generic_index, layout.generic_inputs, count),
    };
    let first = region.base + offset;
    if first + count > usize::from(self.f.signature.stack) {
      return None;
    }
    let bindings = range(first, first + count);
    // The index, limit and step (or iterator, state and control) are
    // hidden throughout this body, including nested loops. Restore the
    // outer frame even when the proposed loop fails to lift.
    let outer = self.attempt.hidden_slots;
    self.attempt.hidden_slots |= range(region.base, first);
    if let Some(target) = region.external_label {
      if !self.has_label(target) {
        self.attempt.hidden_slots = outer;
        return None;
      }
      self.attempt.iteration_labels.push(IterationLabel::new(
        target,
        self.live_at(target) & !self.attempt.hidden_slots,
      ));
    }
    let mut label = self.iteration_label(&region, first + count);
    if let Some(at) = label {
      // The next iterator step reads every enclosing control frame.
      // Those hidden slots are never source-level locals.
      let mut active = IterationLabel::new(
        at,
        self.live_at(at) & Registers::below(region.base) & !self.attempt.hidden_slots,
      );
      active.arm_join = (region.body.start..at)
        .filter(|&pc| self.transfer_target(pc) == Some(at))
        .filter_map(|pc| self.arm_join_after(pc, at))
        .max();
      self.attempt.iteration_labels.push(active);
    }
    let mut body = self.try_lower(|lift| {
      lift
        .try_lower(|lift| lift.labeled_loop_block(region.body.clone(), depth, region.continuation))
        .or_else(|| lift.iteration_with_continue(&region, first + count, depth))
        .or_else(|| lift.closed_iterator_body(&region, first + count, depth))
        .or_else(|| {
          lift.region(
            region.body.start,
            region.body.end,
            depth,
            Some(region.continuation),
          )
        })
    });
    if label.is_some() {
      self.attempt.iteration_labels.pop();
      // Without a reserved close, an empty elseif can have the same
      // pair of jumps. Retry as a normal branch if the label cannot lift.
      if body.is_none() && self.f.compiler.gotos.can_omit_close() {
        label = None;
        body = self.region(
          region.body.start,
          region.body.end,
          depth,
          Some(region.continuation),
        );
      }
    }
    if region.external_label.is_some() {
      self.attempt.iteration_labels.pop();
    }
    self.attempt.hidden_slots = outer;
    let mut body = body?;
    if self.optimization == OptimizationLevel::Roundtrip {
      if let Some(reserved) =
        self.iteration_reserves_nil(region.body.start, region.body.end, bindings)
      {
        if let Some(Stmt::Set(_, values)) = body
          .first_mut()
          .filter(|stmt| stmt.local_initializer() == Some(reserved))
        {
          if let [value @ Expr::Nil] = values.as_mut_slice() {
            *value = Expr::RetainedInitializer(Box::new(Expr::Nil));
          }
        }
      }
    }
    let mut captures = self.iteration_captures(
      &mut body,
      region.body.clone(),
      region.continuation,
      region.base,
      bindings,
    );
    let candidates = self.all_captures & !Registers::below(first + count);
    if self.optimization == OptimizationLevel::Roundtrip && candidates != Registers::EMPTY {
      // A capture elsewhere cannot hold these slots open in this loop.
      // Recover the locals above the controls inside the loop body.
      captures.reusable = candidates
        & !(self.live_at(region.entry)
          | self.live_at(region.continuation)
          | captures.carried
          | self.graph.captures_in(region.body.clone()));
    }
    // Multiple closes can follow an inner loop. A goto to a later
    // one still needs the first boundary to keep each scope separate.
    let label = label.filter(|&target| {
      Stmt::any_in(&body, |stmt| {
        matches!(stmt, Stmt::Goto { label, .. } if (target..=region.body.end).contains(label))
      })
    });
    captures.label = label;
    if let Some(label) = label {
      self.fold_iteration_guard(&mut body, label);
      // A label at the end of the final then block can precede a CLOSE
      // above the iterator's variables. Hoisting it past the block would
      // close at a lower level. Every incoming goto must be inside the arm.
      if matches!(self.ins(label), Some((Op::Close, base, ..)) if base > first + count) {
        if let Some(Stmt::If(test, yes, no)) = body.last_mut() {
          let inside = test.last_test().is_some_and(|at| {
            self
              .plain_jump_target(at + 1)
              .is_some_and(|jump| jump > label)
              && !(region.body.start..at).any(|pc| self.plain_jump_target(pc) == Some(label))
          });
          if no.is_empty() && inside {
            yes.push(Stmt::Label(label));
            captures.label = None;
          }
        }
      }
    }
    // A jump from before a declaration can reach the same close
    // without creating a capture. Its apparent live-in use on the
    // next iteration cannot extend a body local across that close.
    if let (
      Some(target),
      Some(Stmt::Close {
        pc,
        live_after,
        slots,
        ..
      }),
    ) = (label, body.last_mut())
    {
      if target == *pc {
        *live_after &=
          !*slots | Registers::below(first + count) | captures.carried | captures.live_at_exit;
      }
    }
    let controls = regs(region.base, input_count);
    Some(match region.kind {
      IteratorKind::Numeric => Stmt::For(first, controls, body, captures),
      IteratorKind::Generic { count } => Stmt::Each(first, count, controls, body, captures),
    })
  }

  // A goto immediately before 'until' targets the first operand of
  // the test, which lies just outside the lowered body range.
  fn label_repeat_test(&self, body: &mut Vec<Stmt>, pc: usize) {
    if self.has_label(pc) {
      body.push(Stmt::Label(pc));
    }
  }

  fn raise_repeat(&mut self, region: RepeatRegion, depth: usize) -> Option<Stmt> {
    let (start, first) = region.condition.first_operand();
    if matches!(
      (&region.condition, region.exit),
      (GuardExpr::Test { .. }, RepeatExit::Direct)
    ) {
      let condition = self.condition(first, self.predicate(first)?);
      let mut body = self.complete_loop_range(region.entry, first, depth, region.continuation)?;
      self.label_repeat_test(&mut body, first);
      let scope = self.conditional_scope(&mut body, region.entry, first, region.continuation);
      let base = retained_repeat_test_base(&condition);
      return Some(Stmt::Repeat(body, condition, scope, base));
    }
    // The first condition block can still contain the end of the body.
    // Choose a suffix whose producers can all move into its predicate.
    for operand in start.max(first.saturating_sub(MAX_GUARD_SETUP))..=first {
      if self.graph.at(operand).is_some() {
        if let Some(stmt) = self.try_lower(|lift| lift.raise_repeat_at(&region, operand, depth)) {
          return Some(stmt);
        }
      }
    }
    None
  }

  fn raise_repeat_at(
    &mut self,
    region: &RepeatRegion,
    operand: usize,
    depth: usize,
  ) -> Option<Stmt> {
    let mut first_written = Registers::EMPTY;
    let first = region.condition.first_test();
    let mut following = Vec::new();
    let condition = raise_guard(&region.condition, &mut |start, test| {
      let start = if test == first { operand } else { start };
      let (predicate, written) = self.inline_guard_operand(start, test, depth)?;
      if test == first {
        first_written = written;
      } else {
        following.push(InlinedTest::new(start..test, written));
      }
      Some(predicate)
    })?;
    let condition = self.condition_with_terms(first, condition, following);
    let (condition, base) = self.finish_repeat_test(condition, operand, first_written)?;
    let mut body = self.complete_loop_range(region.entry, operand, depth, region.continuation)?;
    match region.exit {
      RepeatExit::Direct => {
        self.label_repeat_test(&mut body, operand);
        let scope = self.conditional_scope(&mut body, region.entry, operand, region.continuation);
        Some(Stmt::Repeat(body, condition, scope, base))
      }
      RepeatExit::Close {
        done,
        restart,
        latch,
      } => {
        // Keep both closes visible for iteration scope recovery.
        let mut done = self.complete_loop_range(done, restart, depth, region.continuation)?;
        // The true arm of the repeat test leaves this loop. Another
        // transfer can give its destination a name, but this edge is
        // still the loop's own exit and takes its own CLOSE.
        if matches!(done.last(), Some(Stmt::Goto { label, .. }) if *label == region.continuation) {
          done.pop();
          done.push(Stmt::Break);
        }
        body.push(Stmt::If(condition, done, Vec::new()));
        body.extend(self.complete_loop_range(restart, latch, depth, region.continuation)?);
        let scope = self.conditional_scope(&mut body, region.entry, latch, region.continuation);
        Some(Stmt::While(
          Vec::new(),
          Condition::synthetic(Expr::Bool(true)),
          body,
          scope,
        ))
      }
    }
  }

  fn raise_while(&mut self, mut region: WhileRegion, depth: usize) -> Option<Stmt> {
    // When the first test guards a goto followed by a break, it
    // belongs to the body. Let the loop's latch determine its kind.
    if self.test_threads_past_goto(region.body, region.break_target())
      && self.scope_exit(region.body).is_some()
    {
      return None;
    }
    let limit = self
      .iteration_local_before_break(&region)
      .map(|(guard, start, base)| {
        region.condition = guard;
        region.body = start;
        region.after_entry_break = None;
        base
      });
    let first = region.condition.first_test();
    let initial = match region.condition {
      GuardExpr::Test { .. } => self.predicate(first)?,
      GuardExpr::Join(..) => self.branch_predicate(first)?,
    };
    let mut following = Vec::new();
    let condition = raise_guard(&region.condition, &mut |start, test| {
      if test == first {
        Some(initial.clone())
      } else {
        let (predicate, written) = self.inline_guard_operand(start, test, depth)?;
        following.push(InlinedTest::new(start..test, written));
        Some(predicate)
      }
    })?;
    let mut condition = self.condition_with_terms(first, condition, following);
    let mut setup = self.complete_loop_range(region.entry, first, depth, region.break_target())?;
    if has_free_break(&setup) {
      return None;
    }
    if let Some((yes, rest)) = self.while_else_break(&region, depth) {
      setup.push(Stmt::If(condition, yes, vec![Stmt::Break]));
      setup.extend(rest);
      let scope = self.conditional_scope(
        &mut setup,
        region.entry,
        region.latch,
        region.break_target(),
      );
      return Some(Stmt::While(
        Vec::new(),
        Condition::synthetic(Expr::Bool(true)),
        setup,
        scope,
      ));
    }
    let mut body =
      self.complete_loop_range(region.body, region.latch, depth, region.break_target())?;
    if let Some(limit) = limit {
      if let Some(Stmt::If(guard, ..)) = body.iter_mut().find(|s| !matches!(s, Stmt::Set(..))) {
        guards::reserve_condition_inputs(&mut guard.expr, limit);
      }
    }
    let scope =
      self.conditional_scope(&mut body, region.entry, region.latch, region.break_target());
    // A close boundary can keep the condition's operand frame separate
    // from the locals captured in the rest of the iteration.
    if let Some(after) = region
      .after_entry_break
      .or_else(|| self.entry_break_continuation(&body, region.break_target()))
      .filter(|_| scope.is_none())
    {
      self.fold_while_entry_break(
        &mut setup,
        &mut condition,
        &mut body,
        region.body,
        region.break_target(),
        after,
      );
    }
    Some(while_with_setup(setup, condition, body, scope))
  }

  // The first term of a compound break can jump to the same exit as
  // the while header. When it computes a local, the next call starts
  // above that local. Keep the initializer in the loop body.
  fn iteration_local_before_break(
    &self,
    region: &WhileRegion,
  ) -> Option<(GuardExpr, usize, usize)> {
    use crate::structure::short_circuit::ShortCircuit;
    let mut guard = &region.condition;
    let after = region.after_entry_break.unwrap_or(region.body);
    // A direct branch can include the final break test in the header.
    if region.after_entry_break.is_none() {
      if self.f.compiler.breaks != crate::dialect::BreakMode::DirectBranch {
        return None;
      }
      let GuardExpr::Join(ShortCircuit::And, prefix, term) = guard else {
        return None;
      };
      if !matches!(**term, GuardExpr::Test { start, test } if start == test) {
        return None;
      }
      guard = prefix;
    }
    let GuardExpr::Join(ShortCircuit::And, header, term) = guard else {
      return None;
    };
    let GuardExpr::Test { start, test } = **term else {
      return None;
    };
    let dst = self.graph.value_destination(test.checked_sub(1)?)?;
    if self.optimization != OptimizationLevel::Roundtrip
      || start >= test
      || !self.graph.at(test)?.flow.reads.contains(dst)
      // The following test can introduce a *different* local in
      // the same slot, leaving the previous test in the header.
      || self.graph.possible_writes(region.body..after)?.contains(dst)
      || self.prepared_value_base(after, region.latch)? != dst + 1
      || self.live_at(start).contains(dst)
    {
      return None;
    }
    Some(((**header).clone(), start, dst + 1))
  }

  // A compound guard can skip over one explicit break from several
  // tests. The last paired jump identifies where the body resumes.
  pub(super) fn entry_break_continuation(&self, body: &[Stmt], exit: usize) -> Option<usize> {
    let Stmt::If(test, yes, no) = body.iter().find(|s| !matches!(s, Stmt::Set(..)))? else {
      return None;
    };
    let last = test.last_test()?;
    (matches!(yes.as_slice(), [Stmt::Break])
      && no.is_empty()
      && self.plain_jump_target(last + 1) == Some(last + 3)
      && self.plain_jump_target(last + 2) == Some(exit))
    .then_some(last + 3)
  }

  pub(super) fn fold_while_entry_break(
    &self,
    setup: &mut Vec<Stmt>,
    condition: &mut Condition,
    body: &mut Vec<Stmt>,
    start: usize,
    exit: usize,
    after: usize,
  ) {
    // An observable store or a binding used after the first test
    // identifies a statement in the loop body. Otherwise a normal
    // header and the following break can reuse the same scratch slots.
    let plan = self.choice_arm(start, exit);
    let live = self.live_at(start) | plan.live;
    let has_body_setup = setup.iter().any(|stmt| match stmt {
      Stmt::Call { .. } => true,
      Stmt::Set(to, _) => to.iter().any(|target| match target {
        Expr::Reg(slot) => live.contains(*slot),
        _ => true,
      }),
      _ => false,
    });
    FoldSharedLoopBreak {
      plan,
      continue_live: self.live_at(after),
      has_body_setup,
    }
    .apply((setup, condition, body));
  }

  fn while_else_break(
    &mut self,
    region: &WhileRegion,
    depth: usize,
  ) -> Option<(Vec<Stmt>, Vec<Stmt>)> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    // A retained else break identifies an if in the loop body, even
    // when the failed entry test jumps straight to the enclosing exit.
    let saved = self.attempt.checkpoint();
    let (join, yes) = self.terminal_else_break(
      region.body,
      region.latch,
      region.break_target(),
      depth + 1,
      |target| target,
    )?;
    if let Some(rest) = self.complete_loop_range(join, region.latch, depth, region.break_target()) {
      return Some((yes, rest));
    }
    self.attempt.restore(saved);
    None
  }

  fn complete_loop_range(
    &mut self,
    start: usize,
    end: usize,
    depth: usize,
    continuation: usize,
  ) -> Option<Vec<Stmt>> {
    if let Some(body) =
      self.try_lower(|lift| lift.labeled_loop_block(start..end, depth, continuation))
    {
      return Some(body);
    }
    let RegionOutput {
      statements: body,
      continuation: after,
    } = LowerRegion.apply(RegionInput {
      lift: self,
      start,
      end,
      depth,
      loop_exit: Some(continuation),
    })?;
    (after == end).then_some(body)
  }

  fn loop_after_terminal(
    &mut self,
    body: &mut Vec<Stmt>,
    index: usize,
    head: usize,
    continuation: Range<usize>,
    latch: usize,
    depth: usize,
  ) -> Option<Stmt> {
    let exit = latch + 1;
    let after = continuation.end;
    if self.has_external_entry(head, exit)
      || self.has_edge(head..continuation.start, continuation.start..exit)
    {
      return None;
    }
    // Find the earliest suffix entirely consumed by the until test.
    // Any preceding instructions remain in the repeat's lexical body.
    let scope = |lift: &Self, body: &mut Vec<Stmt>| {
      lift.conditional_scope(body, head, latch, exit).or_else(|| {
        // A nested loop can close its own captures before this loop's
        // latch. Preserve the bindings open at this entry independently.
        (lift.all_captures != Registers::EMPTY).then(|| ConditionalScope {
          first_local: lift.f.incoming_registers(),
          captures: Box::new(IterationCaptures {
            body_start: head,
            base: lift.f.incoming_registers(),
            label: None,
            shared_close: crate::registers::Registers::EMPTY,
            lexical: Registers::EMPTY,
            carried: lift.captured_at(head),
            reusable: Registers::EMPTY,
            live_at_exit: lift.live_at(exit),
          }),
          closes_after_test: false,
        })
      })
    };
    if self.unconditional_back_edge(latch) == Some(head) {
      let suffix = LowerRetainedRange.apply(RegionInput {
        lift: self,
        start: after,
        end: latch,
        depth: depth + 1,
        loop_exit: Some(exit),
      })?;
      let mut repeated = body.split_off(index);
      repeated.extend(suffix);
      let scope = scope(self, &mut repeated);
      return Some(Stmt::While(
        Vec::new(),
        Condition::synthetic(Expr::Bool(true)),
        repeated,
        scope,
      ));
    }
    for start in after..latch {
      let saved = self.attempt.checkpoint();
      let recovered = self
        .repeat_condition(start, head, latch, depth + 1)
        .and_then(|(condition, base)| {
          let suffix = LowerRetainedRange.apply(RegionInput {
            lift: self,
            start: after,
            end: start,
            depth: depth + 1,
            loop_exit: Some(exit),
          })?;
          let mut repeated = body.split_off(index);
          repeated.extend(suffix);
          self.label_repeat_test(&mut repeated, start);
          let scope = scope(self, &mut repeated);
          Some(Stmt::Repeat(repeated, condition, scope, base))
        });
      if recovered.is_some() {
        return recovered;
      }
      self.attempt.restore(saved);
    }
    None
  }
}

// An initializer captured later in this iteration must stay in the body.
// Move the test there as an early break so the binding is recreated.
pub(super) fn while_with_setup(
  mut setup: Vec<Stmt>,
  condition: Condition,
  body: Vec<Stmt>,
  scope: Option<ConditionalScope>,
) -> Stmt {
  if captures_setup_binding(&setup, &body, scope.as_ref()) {
    setup.push(Stmt::If(
      condition.map_expr(guards::invert_guard),
      vec![Stmt::Break],
      vec![],
    ));
    setup.extend(body);
    Stmt::While(
      Vec::new(),
      Condition::synthetic(Expr::Bool(true)),
      setup,
      scope,
    )
  } else {
    Stmt::While(setup, condition, body, scope)
  }
}

fn captures_setup_binding(setup: &[Stmt], body: &[Stmt], scope: Option<&ConditionalScope>) -> bool {
  scope.is_some_and(|scope| {
    // The CLOSE can also delimit uncaptured declarations used on both
    // sides of the test, below the first captured register.
    let closes_frame = body.iter().any(|s|
      matches!(s, Stmt::Close { base, slots, .. } if *base == scope.first_local && *slots != Registers::EMPTY));
    let candidates = if closes_frame { Registers::ALL } else { crate::simplify::captures(body) };
    let private = candidates & crate::simplify::before(body, Registers::EMPTY, Registers::EMPTY)
      & !(Registers::below(scope.first_local) | scope.captures.carried);
    setup.iter().any(|stmt| {
      matches!(stmt, Stmt::Set(to, _) if to.iter().any(|value|
        matches!(value, Expr::Reg(reg) if private.contains(*reg))))
    })
  })
}

// A loop with several back edges can still have one entry condition.
// Peel its first break guard, keeping any receiver or call setup inside
// the loop so it runs again on every iteration.
fn while_loop(
  mut body: Vec<Stmt>,
  scope: Option<ConditionalScope>,
  entry_break: impl FnOnce(&Condition) -> bool,
) -> Stmt {
  fn break_guard(stmt: &Stmt) -> Option<Condition> {
    let Stmt::If(test, yes, no) = stmt else {
      return None;
    };
    let (test, arm) = match (&yes[..], &no[..]) {
      ([inner], []) => (test.clone(), inner),
      ([], [inner]) => (test.clone().map_expr(negate), inner),
      _ => return None,
    };
    if matches!(arm, Stmt::Break) {
      Some(test)
    } else {
      Some(test.and(break_guard(arm)?))
    }
  }
  if let Some(i) = body
    .iter()
    .position(|stmt| !matches!(stmt, Stmt::Set(..) | Stmt::Call { .. }))
  {
    if let Some(guard) = break_guard(&body[i]).filter(|guard| !entry_break(guard)) {
      let rest = &body[i + 1..];
      let captures_a_binding = captures_setup_binding(&body[..i], rest, scope.as_ref());
      // An early break may follow the initializer of a local that spans
      // the rest of the body. Keep that initializer in the loop's scope.
      if !captures_a_binding {
        let rest = body.split_off(i + 1);
        body.pop();
        return Stmt::While(body, guard.map_expr(guards::invert_guard), rest, scope);
      }
    }
  }
  Stmt::While(
    Vec::new(),
    Condition::synthetic(Expr::Bool(true)),
    body,
    scope,
  )
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::*;
  use crate::func::Chunk;
  use crate::pass::Analyze;
  use crate::source::OptimizationLevel;
  use crate::structure::{AnalyzeLoopRegions, ControlFlowGraph};
  use crate::TestResult;
  use deluac_vm::mlua::Lua;

  #[test]
  fn raises_a_repeat_from_the_independent_pass_output() -> TestResult {
    let lua = Lua::new();
    let bytes = lua
      .load(
        r#"
      repeat
        local value = Read()
        if value == nil then break end
        Record(value)
      until value == 0
    "#,
      )
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let mut lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let plan = AnalyzeLoopRegions
      .analyze(&ControlFlowGraph::build(&lift.graph).unwrap())
      .remove(&0)
      .unwrap()
      .remove(0);
    assert!(lift.loop_regions.is_empty());
    let recovered = LiftLoopRegion.apply((&mut lift, plan, 0));
    assert!(matches!(recovered, Some(Stmt::Repeat(..))), "{recovered:?}");
    Ok(())
  }

  #[test]
  fn raises_a_while_with_separate_setup_and_body_from_the_pass_output() -> TestResult {
    let bytes = Lua::new()
      .load("while Ready() do Emit() end")
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let mut lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let plan = AnalyzeLoopRegions
      .analyze(&ControlFlowGraph::build(&lift.graph).unwrap())
      .remove(&0)
      .unwrap()
      .remove(0);
    let recovered = LiftLoopRegion.apply((&mut lift, plan, 0));
    assert!(
      matches!(&recovered, Some(Stmt::While(setup, _, body, _))
        if !setup.is_empty() && !body.is_empty()),
      "{recovered:?}"
    );
    Ok(())
  }

  #[test]
  fn raises_the_planned_compound_test_as_one_while_condition() -> TestResult {
    let bytes = Lua::new()
      .load("while A() and B() or C() do Emit() end")
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let mut lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let plan = AnalyzeLoopRegions
      .analyze(&ControlFlowGraph::build(&lift.graph).unwrap())
      .remove(&0)
      .unwrap()
      .remove(0);
    let recovered = LiftLoopRegion.apply((&mut lift, plan, 0));
    assert!(
      matches!(&recovered, Some(Stmt::While(_, test, body, _)) if matches!(test.expr, Expr::Binary("or", ..)) && body.len() == 2),
      "{recovered:?}"
    );
    Ok(())
  }
}
