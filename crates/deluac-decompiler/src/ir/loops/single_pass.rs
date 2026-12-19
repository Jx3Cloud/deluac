//! One-pass repeat loops whose latches were removed or left unreachable.
use super::{
  has_free_break, negate, Condition, Expr, IteratorRegion, Lift, OptimizationLevel, Registers, Stmt,
};
use crate::bytecode::{Op, WordOrigin};
use crate::dialect::{BreakMode, CloseMode, GotoMode};
use crate::pass::Transform;
use std::ops::Range;

impl Lift<'_> {
  fn captured_repeat(&self, mut body: Vec<Stmt>, range: Range<usize>, exit: usize) -> Option<Stmt> {
    let scope = self.conditional_scope(&mut body, range.start, range.end, exit)?;
    // A literal test needs no register. Captured bindings remain in
    // scope through the test, including the highest slot in the frame.
    let limit = usize::from(self.f.signature.stack);
    Some(Stmt::Repeat(
      body,
      Condition::synthetic(Expr::Bool(true)),
      Some(scope),
      Some(limit),
    ))
  }

  // In Lua 5.1 a captured local makes even "repeat ... until true"
  // close the body on both paths. The jump back remains unreachable.
  pub(in crate::ir) fn literal_repeat_latch(&self, head: usize, end: usize) -> Option<usize> {
    if self.f.compiler.closes != CloseMode::Instruction
      || self.optimization != OptimizationLevel::Roundtrip
    {
      return None;
    }
    let latch = if self.f.language.closing_variables
      && end >= head + 5
      && matches!(self.ins(end - 1), Some((Op::Close, ..)))
      && self.plain_jump_target(end - 2) == Some(head)
    {
      end - 2
    } else {
      self.loop_latch(head, end)?
    };
    if latch < head + 4 {
      return None;
    }
    let (Op::Close, base, ..) = self.ins(latch - 3)? else {
      return None;
    };
    (self.plain_jump_target(latch - 2) == Some(latch + 1)
      && matches!(self.ins(latch - 1), Some((Op::Close, other, ..)) if other == base)
      && !self.has_external_entry(head, latch + 1)
      && !self.has_edge(head..latch - 3, latch - 2..latch + 1))
    .then_some(latch)
  }

  pub(super) fn literal_repeat(
    &mut self,
    entry: usize,
    end: usize,
    depth: usize,
  ) -> Option<(Stmt, usize)> {
    let latch = self.literal_repeat_latch(entry, end)?;
    let stmt = self.try_lower(|lift| {
      let body = lift.complete_loop_range(entry, latch - 2, depth + 1, latch + 1)?;
      lift.captured_repeat(body, entry..latch - 2, latch + 1)
    })?;
    Some((stmt, latch + 1))
  }

  // A one-pass repeat can implement continue inside a for loop. Its
  // breaks skip the final flag update, then the outer test decides
  // whether to leave the iterator. The repeat itself has no back edge.
  pub(super) fn iteration_with_continue(
    &mut self,
    region: &IteratorRegion,
    flag: usize,
    depth: usize,
  ) -> Option<Vec<Stmt>> {
    let start = region.body.start;
    let end = region.body.end;
    let closes_iteration = self.f.language.closing_variables
      && end >= start + 7
      && matches!(self.ins(end-2), Some((Op::Close, base,..)) if base==region.base);
    let mut exits = self.exit_targets(region.continuation);
    if closes_iteration
      && matches!(self.ins(region.continuation),Some((Op::Close,base,..)) if base==region.base)
    {
      exits.extend(self.exit_targets(region.continuation + 1));
    }
    if self.optimization != OptimizationLevel::Roundtrip
      || end < start + 6
      || !exits.contains(&self.plain_jump_target(end - 1)?)
      || self.graph.lift(start).ok()?.boolean_load(false, false) != Some(flag)
    {
      return None;
    }
    let separate_test = end - 3 - usize::from(closes_iteration);
    let test = match self.f.compiler.breaks {
      BreakMode::SeparateJump
        if self.plain_jump_target(separate_test + 1) == Some(end)
          && matches!(self.ins(separate_test), Some((Op::Test, r, _, 1, ..)) if r == flag) =>
      {
        separate_test
      }
      BreakMode::DirectBranch if matches!(self.ins(end - 2), Some((Op::Test, r, _, 0, ..)) if r == flag) => {
        end - 2
      }
      _ => return None,
    };
    if self.graph.lift(test - 1).ok()?.boolean_load(true, false) != Some(flag)
      // A normal if/else can join at the flag test as well. When
      // break reserves a CLOSE, only a jump with that reservation
      // can identify the exit of a one-pass repeat.
      || !(start + 1..test - 1).any(|pc| {
        self.plain_jump_target(pc) == Some(test)
          && (self.f.compiler.gotos != GotoMode::ReservedClose
            || self.f.code[pc].origin == WordOrigin::ReservedClose)
      })
      || self.has_external_entry(start, end)
      || self.has_edge(start + 1..test, 0..start + 1)
      || self.has_edge(start + 1..test, (test + 1)..self.f.code.len())
    {
      return None;
    }
    let repeated = self.try_lower(|lift| {
      // A terminal break can leave the final flag update unreachable.
      // It still belongs to the repeat and affects its closing jump.
      let body = super::LowerRetainedRange.apply(super::RegionInput {
        lift,
        start: start + 1,
        end: test,
        depth: depth + 1,
        loop_exit: Some(test),
      })?;
      if !has_free_break(&body) {
        return None;
      }
      Some(Stmt::Repeat(
        body,
        Condition::synthetic(Expr::Bool(true)),
        None,
        None,
      ))
    })?;
    Some(vec![
      Stmt::assign(
        vec![Expr::Reg(flag)],
        vec![Expr::RetainedInitializer(Box::new(Expr::Bool(false)))],
      ),
      repeated,
      Stmt::If(
        self.condition(test, negate(Expr::RetainedLocal(flag))),
        vec![Stmt::Break],
        Vec::new(),
      ),
    ])
  }

  // Lua 5.2 and 5.3 can thread a closing jump to the iterator step.
  // A single close ends the repeat. With three closes the other two
  // end the surrounding body and the iterator bindings respectively.
  pub(super) fn closed_iterator_body(
    &mut self,
    region: &IteratorRegion,
    first: usize,
    depth: usize,
  ) -> Option<Vec<Stmt>> {
    if self.f.compiler.closes != CloseMode::Jump
      || self.optimization != OptimizationLevel::Roundtrip
      // A break from the synthetic repeat skips its final CLOSE.
      // Only native lexical bindings close implicitly on that path.
      || self.attempt.possible_cells & !Registers::below(first) != Registers::EMPTY
    {
      return None;
    }
    let start = region.body.start;
    let end = region.body.end;
    if end < start + 5 {
      return None;
    }
    let closes = |pc, slot| matches!(self.ins(pc), Some((Op::Close, base, ..)) if base == slot);
    let nested = closes(end - 1, region.base + 3) && closes(end - 2, first);
    let close = if nested { end - 3 } else { end - 1 };
    // Two closes with different bases end an inner branch and then
    // its enclosing body. A repeat here would lose the inner close.
    if !closes(close, first)
      || !nested && matches!(self.ins(close - 1), Some((Op::Close, slot, ..)) if slot > first)
    {
      return None;
    }
    let mut entry = start;
    let mut base = first;
    let exit = if nested {
      // The outer body initializes captured locals before the first
      // guard. Only slots above those bindings belong to the repeat.
      let captured = self.captured_at(close);
      while entry < close
        && captured.contains(base)
        && self.graph.value_destination(entry) == Some(base)
      {
        entry += 1;
        base += 1;
      }
      if entry == start || captured & !Registers::below(base) == Registers::EMPTY {
        return None;
      }
      let test = self.next_guard_test(entry, close)?;
      if self.plain_jump_target(test + 1) != Some(close + 1) {
        return None;
      }
      close + 1
    } else {
      let test = self.next_guard_test(start, close)?;
      if !matches!(self.ins(test + 1), Some((Op::Jmp, a, ..)) if a == base + 1)
        || self.target(test + 1) != Some(close)
        || self.captured_at(test) & !Registers::below(base) != Registers::EMPTY
      {
        return None;
      }
      close
    };
    self.try_lower(|lift| {
      let mut all = lift.complete_loop_range(start, entry, depth, region.continuation)?;
      let mut body = lift.complete_loop_range(entry, close, depth + 1, exit)?;
      if !has_free_break(&body) {
        return None;
      }
      let mut final_close = lift.lift_local_close(close, close + 1, end, base, &body)?;
      if let Stmt::Close { live_after, .. } = &mut final_close {
        // A guard that skips the capture can still reach the shared
        // CLOSE. Only registers carried past the iterator survive it.
        *live_after &= Registers::below(base) | lift.live_at(region.continuation);
      }
      body.push(final_close);
      all.push(lift.captured_repeat(body, entry..close + 1, region.continuation)?);
      all.extend(lift.complete_loop_range(close + 1, end, depth, region.continuation)?);
      Some(all)
    })
  }
}
