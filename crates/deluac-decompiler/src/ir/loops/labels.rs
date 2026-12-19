//! Recover labels that belong to an iteration or a block within it.
//! A jump to the same instruction can represent a break from an inner
//! loop or a goto to a label supplied by its enclosing loop.

use crate::bytecode::Op;
use crate::dialect::GotoMode;
use crate::ir::{CloseKind, IterationLabel, Lift, LocalScopeEnd, OptimizationLevel, Stmt};
use crate::registers::Registers;
use crate::structure::{IteratorKind, IteratorRegion, LoopRegion};
use std::ops::Range;

struct BlockLabel {
  target: usize,
  // First instruction after the label and any CLOSE it owns.
  after: usize,
  base: usize,
  // At a join, both arms have already closed their bindings.
  at_join: bool,
}

impl Lift<'_> {
  // A goto to a terminal label in a while body has been threaded
  // through the latch to the next condition. When an else arm follows,
  // both the goto and the jump over the else lead to that same head.
  pub(in crate::ir) fn doubled_back_edge(&self, pc: usize, head: usize) -> bool {
    self.unconditional_back_edge(pc) == Some(head)
      && self.unconditional_back_edge(pc + 1) == Some(head)
  }

  // Generic for closes its own control frame after TFORLOOP. That
  // CLOSE belongs to the iterator even if a jump immediately follows.
  pub(in crate::ir) fn transfer_close(&self, pc: usize) -> Option<usize> {
    let (Op::Close, base, ..) = self.ins(pc.checked_sub(1)?)? else {
      return None;
    };
    (pc < 3 || self.f.code[pc - 3].op != Op::TForLoop).then_some(base)
  }

  // A transfer to the next iteration can leave a second jump over
  // the else arm. Its destination is the arm join inside this loop.
  pub(super) fn arm_join_after(&self, pc: usize, end: usize) -> Option<usize> {
    if pc == 0 || self.f.code[pc - 1].op.is_test() {
      return None;
    }
    self
      .plain_jump_target(pc + 1)
      .filter(|&join| join > pc + 2 && join < end)
  }

  // A jump over this jump distinguishes a conditional goto from
  // a branch that merely finishes at the loop's lexical close.
  fn guarded_transfer(&self, pc: usize, start: usize) -> bool {
    self.f.compiler.gotos == GotoMode::SeparateJump
      && pc > start
      && !matches!(self.ins(pc + 1), Some((Op::LoadBool, _, _, 1, _)))
      && self.plain_jump_target(pc - 1).is_some_and(|to| {
        to == pc + 1 || to == pc + 2 && self.plain_jump_target(pc + 1).is_some()
            // The last test in an arm can skip the goto and the else.
            // Its failed edge is threaded through the else separator.
            || to > pc + 2 && self.plain_jump_target(pc + 1) == Some(to)
      })
  }

  // A guard inside an arm ending in a break can skip the remainder
  // of the iteration. In 5.2 and 5.3 this is a direct test edge to
  // the loop step or its final CLOSE. An else following the break
  // would require another jump that isn't present.
  fn skip_before_break(&self, body: Range<usize>, step: usize, exit: usize) -> Option<usize> {
    if self.f.compiler.gotos != GotoMode::DirectBranch {
      return None;
    }
    let end = body.end;
    let mut arm_end = 0;
    for pc in body.skip(1) {
      if !self.f.code[pc - 1].op.is_test() {
        continue;
      }
      let Some(to) = self.transfer_target(pc) else {
        continue;
      };
      if pc < arm_end
        && (to == step
          || to < end && to > arm_end && (to..end).all(|at| self.f.code[at].op == Op::Close))
      {
        return Some(to);
      }
      if to > pc + 3 && to < end {
        let last = to - 1 - usize::from(matches!(self.ins(to - 1), Some((Op::Close, ..))));
        if self.transfer_target(last) == Some(exit) && !self.f.code[last - 1].op.is_test() {
          arm_end = arm_end.max(last);
        }
      }
    }
    None
  }

  fn exited_iterators(
    &self,
    start: usize,
    pc: usize,
    target: usize,
  ) -> impl Iterator<Item = &IteratorRegion> {
    self
      .loop_regions
      .range(start..pc)
      .rev()
      .flat_map(|(_, regions)| regions)
      .filter_map(move |region| match region {
        LoopRegion::Iterator(inner)
          if inner.external_label == Some(target) && inner.body.contains(&pc) =>
        {
          Some(inner)
        }
        _ => None,
      })
  }

  // A goto can land at the loop's lexical CLOSE. Its implicit
  // reads belong to this iteration, not the next. Lua 5.5 can
  // additionally replace its reserved close with a physical one.
  fn while_close_label(
    &self,
    head: usize,
    latch: usize,
    skipped: Option<usize>,
  ) -> Option<IterationLabel> {
    let mut target = latch;
    let mut level = usize::MAX;
    while target > head {
      let Some((Op::Close, base, ..)) = self.ins(target - 1) else {
        break;
      };
      target -= 1;
      level = level.min(base);
    }
    if target == latch {
      return None;
    }
    let (_, base, ..) = self.ins(target)?;
    let transfers = skipped == Some(target)
      || (head..target).any(|pc| {
        let Some(to) = self.plain_jump_target(pc) else {
          return false;
        };
        if to != target {
          // A guarded goto can skip the last arm, whose final jump
          // takes the other path to the closing label.
          return to > pc + 1
            && to < target
            && self.guarded_transfer(pc, head)
            && self.plain_jump_target(to - 1) == Some(target);
        }
        self.scope_exit(pc).is_some()
          || self.guarded_transfer(pc, head)
          || self.arm_join_after(pc, target).is_some()
          || self.skips_capture(pc, target)
          || self.f.code[pc].origin == crate::bytecode::WordOrigin::ReservedClose
          || self.f.compiler.gotos == GotoMode::ReservedClose
            && self.transfer_close(pc) == Some(base)
      });
    // Each consecutive close can end more locals. Only those below
    // every boundary are still available after the label.
    transfers.then(|| {
      IterationLabel::new(
        target,
        self.live_at(target) & Registers::below(level) & !self.attempt.hidden_slots,
      )
    })
  }

  pub(in crate::ir) fn with_while_label(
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
    let skipped = self.skip_before_break(head..latch, head, latch + 1);
    let mut has_transfer = skipped == Some(head);
    for pc in head..latch {
      if self.plain_jump_target(pc) != Some(head) {
        continue;
      }
      if let Some(base) = self.transfer_close(pc) {
        if self.captured_at(pc - 1) & !Registers::below(base) == Registers::EMPTY {
          // A generic iterator can close its control frame on the way
          // to a terminal label even without a captured local.
          if !self
            .exited_iterators(head, pc, head)
            .any(|inner| matches!(inner.kind, IteratorKind::Generic { .. }) && inner.base == base)
          {
            backward = true;
            break;
          }
          has_transfer = true;
        }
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
    if !backward {
      if let Some(terminal) = self.while_close_label(head, latch, skipped) {
        label = terminal;
        has_transfer = true;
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

  // One edge of a guard can lead to the repeat condition, or
  // the CLOSE just before it, while the other exits the loop.
  pub(in crate::ir) fn exit_after_skip(&self, pc: usize) -> Option<usize> {
    let next = match self.f.compiler.gotos {
      GotoMode::DirectBranch if pc > 0 && self.f.code[pc - 1].op.is_test() => {
        pc + 1 + usize::from(matches!(self.ins(pc + 1), Some((Op::Close, ..))))
      }
      GotoMode::SeparateJump if self.threaded_exit_test(pc + 1).is_some() => pc + 1,
      _ => return None,
    };
    self.plain_jump_target(next)
  }

  // A goto can skip a declaration or leave the control frame of
  // a generic iterator. In either case the label has a closing
  // instruction even if no local is captured at the jump itself.
  fn repeat_label_close(&self, body: &Range<usize>) -> Option<BlockLabel> {
    let latch = *self.loop_headers().get(&body.start)?;
    if latch <= body.end || !self.has_latch_test(latch) {
      return None;
    }
    let first = body.end.saturating_sub(2).max(body.start);
    let mut close = body.end;
    while close > first && matches!(self.ins(close - 1), Some((Op::Close, ..))) {
      close -= 1;
    }
    if close == body.end {
      return None;
    }
    (body.start..close).find_map(|pc| {
      let target = self.transfer_target(pc)?;
      if !(close..body.end).contains(&target)
        || self.active_iteration_label(target).is_some()
        || self.has_label(target)
      {
        return None;
      }
      let (Op::Close, base, ..) = self.ins(target)? else {
        return None;
      };
      let terminal = self.skips_capture(pc, target)
        || self.exit_after_skip(pc).is_some_and(|exit| exit > latch)
        || self
          .transfer_close(pc)
          .is_some_and(|level| self.closes_at_terminal_label(pc, level))
        || self
          .exited_iterators(body.start, pc, target)
          .next()
          .is_some();
      (terminal && self.attempt.possible_cells & !Registers::below(base) == Registers::EMPTY)
        .then_some(BlockLabel {
          target,
          after: target + 1,
          base,
          at_join: false,
        })
    })
  }

  fn block_label(&self, body: Range<usize>, exit: usize) -> Option<BlockLabel> {
    self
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
        .then_some(BlockLabel {
          target,
          after,
          base: scope.base,
          at_join: target == scope.lexical_pc + 1 && self.transfer_close(pc) == Some(scope.base),
        })
      })
      .or_else(|| self.repeat_label_close(&body))
  }

  pub(super) fn labeled_loop_block(
    &mut self,
    body: Range<usize>,
    depth: usize,
    exit: usize,
  ) -> Option<Vec<Stmt>> {
    if self.optimization != OptimizationLevel::Roundtrip || self.all_captures == Registers::EMPTY {
      return None;
    }
    let BlockLabel {
      target,
      mut after,
      base,
      at_join,
    } = self.block_label(body.clone(), exit)?;
    // A terminal label can have one CLOSE for its jump and a
    // second for the enclosing block immediately before until.
    // Keep them together if no path enters between the two.
    let mut boundary = match self.ins(target) {
      Some((Op::Close, first, ..)) => Some(first),
      _ => None,
    };
    // Keep an iterator's final CLOSE separate. It ends the loop
    // variables themselves even when a jump ends the body locals.
    if !at_join
      && after > target
      && after + 1 == body.end
      && !matches!(self.ins(body.end), Some((Op::ForLoop | Op::TForLoop, ..)))
    {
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
            kind: CloseKind::Scope(slots),
          });
        }
      }
      result.push(Stmt::Locals(
        Registers::EMPTY,
        block,
        LocalScopeEnd::Label(target),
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

  pub(super) fn iteration_label(&self, region: &IteratorRegion, locals: usize) -> Option<usize> {
    if self.optimization != OptimizationLevel::Roundtrip || !self.f.language.goto_keyword {
      return None;
    }
    let end = region.body.end;
    if let Some(target) = self.skip_before_break(region.body.clone(), end, region.continuation) {
      return Some(target);
    }
    region.body.clone().find_map(|pc| {
      let target = self.transfer_target(pc)?;
      // Locals in the body and the iterator variables can each
      // require a close at the terminal label.
      if target > end || target <= pc || !(target..end).all(|at| self.f.code[at].op == Op::Close) {
        return None;
      }
      // The control frame of a nested generic loop has its own
      // CLOSE. Its break cannot select the enclosing loop's label.
      if target >= 2 && target < end && self.f.code[target - 2].op == Op::TForLoop {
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
      let separate = self.guarded_transfer(pc, region.body.start);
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
}
