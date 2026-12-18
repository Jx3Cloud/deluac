//! Reconstruct short-circuit returns. Roundtrip keeps the syntax that
//! caused jump threading. Readable output follows the actual target,
//! even when it bypasses the source-level literal.
mod exits;
mod plan;
mod tail;

use super::{BranchStep, RegionBounds};
use crate::bytecode::{Op, Operation, Test};
use crate::ir::{binary, negate, Expr, Lift, LocalScopeEnd, ReturnSite, Stmt};
use crate::registers::{range, Registers};
use crate::structure::short_circuit::GuardExpr;

#[derive(Clone, Copy)]
struct LiteralTail {
  jump: usize,
  return_pc: usize,
  result: usize,
  truth: bool,
}

#[derive(Clone, Copy)]
enum ExitValue {
  Literal,
  Operand(usize),
  Mixed,
}

struct LiteralReturn {
  tail: LiteralTail,
  guard: GuardExpr,
  then_start: usize,
  exit: ExitValue,
}

fn scalar_return(base: usize, start: usize, pc: usize, value: Expr) -> Stmt {
  let mut site = ReturnSite::at(base, pc);
  site.instructions.start = start;
  Stmt::Return {
    site: Some(site),
    values: vec![value],
  }
}

impl LiteralTail {
  fn alias(&self, slots: Registers) -> Stmt {
    let mut site = ReturnSite::at(self.result, self.return_pc);
    site.reserved = slots;
    Stmt::Return {
      site: Some(site),
      values: vec![Expr::Reg(self.result)],
    }
  }

  // Even a skipped call can determine the frame size observed by an
  // earlier callback. Preserve that space without executing the call.
  fn return_value(&self, start: usize, peak: Option<usize>, value: Expr) -> Stmt {
    let Some(top) = peak else {
      return scalar_return(self.result, start, self.return_pc, value);
    };
    let slots = range(self.result, top + 1);
    let init = Stmt::assign(slots.iter().map(Expr::Reg).collect(), vec![value])
      .at_operands(start..self.return_pc);
    Stmt::locals(slots, vec![init, self.alias(slots)])
  }

  // Read the operand once. On fallthrough the then arm can reuse
  // its temporary immediately, including in a call.
  fn test_once(
    &self,
    lift: &Lift<'_>,
    pc: usize,
    span: std::ops::Range<usize>,
    value: Expr,
    truthy: bool,
    peak: Option<usize>,
  ) -> Stmt {
    let slots = range(self.result, peak.unwrap_or(self.result) + 1);
    let init = Stmt::assign(slots.iter().map(Expr::Reg).collect(), vec![value]).at_operands(span);
    let value = Expr::Reg(self.result);
    let condition = lift.condition(pc, if truthy { value } else { negate(value) });
    let guard = Stmt::If(condition, vec![self.alias(slots)], vec![]);
    Stmt::Locals(slots, vec![init, guard], LocalScopeEnd::BeforeReuse)
  }
}

impl LiteralReturn {
  fn then_arm(&self, lift: &mut Lift<'_>, bounds: &RegionBounds) -> Option<Vec<Stmt>> {
    let yes = lift.region(
      self.then_start,
      self.tail.jump - 1,
      bounds.depth + 1,
      bounds.loop_exit,
    )?;
    matches!(yes.last(), Some(Stmt::Return { .. })).then_some(yes)
  }

  // A literal on the left of OR can skip a complete extra test.
  // Its false edge can still be threaded into the final return.
  fn skipped_test(&self, lift: &mut Lift<'_>, depth: usize) -> Option<(usize, Expr)> {
    let start = self.then_start;
    let then = lift.plain_jump_target(start)?;
    if then < start + 2 || then > self.tail.jump - 2 {
      return None;
    }
    let test = then - 2;
    let dest = lift.plain_jump_target(test + 1)?;
    if dest != self.tail.return_pc && dest != lift.plain_jump_target(self.tail.jump)? {
      return None;
    }
    if test == start {
      // Two bare jumps encode `true or false`. The second jump
      // can bypass the whole else expression to materialize false.
      return Some((then, binary("or", Expr::Bool(true), Expr::Bool(false))));
    }
    if !lift.ins(test)?.0.is_test() || *lift.next_control().get(start + 1)? != test {
      return None;
    }
    let last = self.test_operand(lift, start + 1, test, depth)?;
    Some((then, binary("or", Expr::Bool(true), last)))
  }

  fn predicate(&self, lift: &mut Lift<'_>, guard: &GuardExpr, depth: usize) -> Option<Expr> {
    crate::ir::guards::raise_guard(guard, &mut |start, test| {
      self.test_operand(lift, start, test, depth)
    })
  }

  fn test_operand(
    &self,
    lift: &mut Lift<'_>,
    start: usize,
    test: usize,
    depth: usize,
  ) -> Option<Expr> {
    if lift.ins(test)?.0 == Op::Jmp {
      return Some(Expr::Bool(false));
    }
    let mut value = lift.predicate_with_base(test, self.tail.result)?;
    if lift.retained_tests.is_none() {
      let jump = lift.plain_jump_target(test + 1)?;
      let literal = lift.plain_jump_target(self.tail.jump)?;
      if self.tail.disjunction_edge(lift, test, jump, literal)
        && lift.plain_jump_target(test + 2) == Some(literal)
      {
        value = binary("or", negate(value), Expr::Bool(true));
      }
    }
    if start == test {
      return Some(value);
    }
    let (value, written) = lift.inline_operand(start, test, value, depth)?;
    (written & Registers::below(self.tail.result) == Registers::EMPTY).then_some(value)
  }

  // A temporary used by the first test can be reused by the second.
  // Keep its producer inside the expression to avoid shifting that test.
  fn inline_prefix(
    &self,
    lift: &Lift<'_>,
    pc: usize,
    body: &[Stmt],
    mut value: Expr,
  ) -> Option<(Expr, usize, usize)> {
    let mut kept = body.len();
    let mut start = pc;
    // A NOT or lookup can overwrite its own input. Hoist the whole
    // computation into the new scope or its own declaration could
    // shadow an input that is still needed.
    // A call may also have arguments staged above the function.
    // Substitute them in reverse bytecode order as part of the same
    // expression, stopping at the first register owned by the caller.
    let temporaries = !Registers::below(self.tail.result);
    while value.reads() & temporaries != Registers::EMPTY {
      if pc - start >= crate::ir::guards::MAX_GUARD_SETUP {
        return None;
      }
      kept = kept.checked_sub(1)?;
      let Stmt::Set(to, from) = &body[kept] else {
        return None;
      };
      let span = to.range()?;
      let [Expr::Reg(r)] = to.as_slice() else {
        return None;
      };
      if !temporaries.contains(*r)
        || !value.reads().contains(*r)
        || from.len() != 1
        || span.end != start
        || span.start >= start
      {
        return None;
      }
      start = span.start;
      let retained;
      let source = if matches!(from[0], Expr::Nil | Expr::Bool(_))
        && !value.callback_free()
        && lift
          .retained_tests
          .as_ref()
          .is_some_and(|state| state.frame.is_some())
      {
        retained = Expr::RetainedInitializer(Box::new(from[0].clone()));
        &retained
      } else {
        &from[0]
      };
      let mut use_site = Stmt::synthetic_return(vec![value]);
      if !crate::simplify::substitute_with_cells(
        &mut use_site,
        *r,
        source,
        lift.captured_at(start),
        lift.attempt.possible_cells,
      ) {
        return None;
      }
      let Stmt::Return { mut values, .. } = use_site else {
        unreachable!()
      };
      value = values.pop()?;
    }
    if start < pc && lift.has_external_entry(start, self.tail.return_pc + 1) {
      return None;
    }
    Some((value, start, kept))
  }

  // A failed test supplies the false or nil result. On the other
  // edge, recover just the expression needed by the first RETURN.
  fn conjunction(&self, lift: &mut Lift<'_>, depth: usize, input: Expr) -> Option<Expr> {
    let first_return = self.tail.jump - 2;
    let (Op::Return, returned, 2, ..) = lift.ins(first_return)? else {
      return None;
    };

    let rhs = if first_return == self.then_start {
      if matches!(self.exit, ExitValue::Operand(r) if r == returned) {
        return Some(input);
      }
      Expr::Reg(returned)
    } else {
      let (value, writes) =
        lift.inline_operand(self.then_start, first_return, Expr::Reg(returned), depth)?;
      if writes & Registers::below(self.tail.result) != Registers::EMPTY
        || !writes.contains(returned)
      {
        return None;
      }
      value
    };
    Some(binary("and", input, rhs))
  }
}

impl Lift<'_> {
  fn constant_test_sense(&self, pc: usize) -> Option<bool> {
    let (Op::Test, src, _, sense, _) = self.ins(pc)? else {
      return None;
    };
    let (Op::LoadNil | Op::LoadBool | Op::LoadK, dst, ..) = self.ins(pc.checked_sub(1)?)? else {
      return None;
    };
    (src == dst).then_some(sense != 0)
  }

  // Lua drops an untested final true. An earlier true in the same
  // disjunction can still clear a slot on the false path. Once that
  // slot accounts for the whole frame the skipped arm can disappear.
  fn conditional_clear(&self, pc: usize, then_pc: usize) -> Option<Stmt> {
    self.retained_tests.as_ref()?.frame?;
    if then_pc != pc + 5 || self.constant_test_sense(pc + 3) != Some(true) {
      return None;
    }
    let r = self.graph.lift(pc + 2).ok()?.boolean_load(true, false)?;
    if r + 1 != usize::from(self.f.signature.stack)
      || r < self.f.incoming_registers()
      || self.captured_at(pc).contains(r)
    {
      return None;
    }
    let gate = self.condition(pc, self.predicate_with_base(pc, r)?);
    let value = Expr::RetainedInitializer(Box::new(Expr::Bool(true)));
    let init = Stmt::assign(vec![Expr::Reg(r)], vec![value]).at_operands(pc + 2..pc + 3);
    let write = Stmt::locals(crate::registers::slot(r), vec![init]);
    Some(Stmt::If(gate, vec![write], Vec::new()))
  }

  // In "condition or true" both outcomes reach the same arm. Preserve
  // every evaluation in the condition, even when the else arm can go.
  fn return_after_test(&mut self, pc: usize, bounds: &RegionBounds) -> Option<BranchStep> {
    let Operation::Test(_) = self.graph.at(pc)?.operation else {
      return None;
    };
    let then_pc = self.plain_jump_target(pc + 1)?;
    // Negating a loaded nil or false can fold it before the compiler
    // has allocated its slot. Leave that test to ordinary branch lifting.
    if self
      .retained_tests
      .as_ref()
      .is_some_and(|t| t.frame.is_some())
    {
      if self.constant_test_sense(pc).is_some() {
        return None;
      }
    } else if self.retained_tests.is_none() && self.constant_test_sense(then_pc - 2) == Some(false)
    {
      return None;
    }
    let mut ret = *self.next_control().get(then_pc)?;
    if self.ins(ret)?.0 == Op::TailCall {
      ret += 1;
    }
    if self.ins(ret)?.0 != Op::Return {
      return None;
    }
    let other = ret + 2;
    let join = bounds.arm_target(self.plain_jump_target(ret + 1)?);
    if join <= other
      || join > bounds.end
      || self.has_external_entry(pc, join)
      || self.cuts_loop(pc, join)
    {
      return None;
    }
    let end = join - 1;
    let (Op::Return, result, ..) = self.ins(end)? else {
      return None;
    };
    if self.captured_at(pc).contains(result) || result >= usize::from(self.f.signature.stack) {
      return None;
    }
    let no = if self.plain_jump_target(other).is_some() {
      let tail = LiteralTail::identify(self, other, end)?;
      let value = tail.spelling(self, bounds.depth)?;
      vec![tail.return_value(other, None, value)]
    } else {
      self.region(other, join, bounds.depth + 1, bounds.loop_exit)?
    };
    let yes = self.region(then_pc, ret + 1, bounds.depth + 1, bounds.loop_exit)?;
    let mut base = result;
    // Returning a parameter does not locate the first free register.
    // Use the other arm or the temporary holding a comparison input.
    if other == end {
      if let Some(b) = self.branch_value_base(pc) {
        base = base.max(b);
      }
      if matches!(
        self.graph.at(pc)?.operation,
        Operation::Test(Test::Compare { .. })
      ) {
        if let Some((Op::GetTable, r, ..)) = pc.checked_sub(1).and_then(|i| self.ins(i)) {
          base = base.max(r);
        }
      }
    }
    if let Some(write) = self.conditional_clear(pc, then_pc) {
      return Some(BranchStep::pair(
        join,
        [write, Stmt::locals(Registers::EMPTY, yes)],
      ));
    }
    let first = self.predicate_with_base(pc, base)?;
    let expr = if then_pc == pc + 2 {
      negate(first)
    } else if then_pc == pc + 3 && self.plain_jump_target(pc + 2) == Some(then_pc) {
      // Both edges jump to the then arm. The extra jump belongs
      // to the constant on the right of the conjunction.
      binary("and", first, Expr::Bool(true))
    } else {
      let last = then_pc - 2;
      if *self.next_control().get(pc + 2)? != last
        || !matches!(self.graph.at(last)?.operation, Operation::Test(_))
      {
        return None;
      }
      let mut right = negate(self.predicate_with_base(last, result)?);
      if last > pc + 2 {
        let (value, writes) = self.inline_operand(pc + 2, last, right, bounds.depth)?;
        if writes & Registers::below(result) != Registers::EMPTY {
          return None;
        }
        right = value;
      }
      // When the last literal jumps on truth, negating it can
      // reverse both the LOADBOOL and TEST instructions. Preserve
      // the disjunction that led both edges to the same return.
      if self.constant_test_sense(last) == Some(true) && self.constant_test_sense(pc) != Some(false)
      {
        binary("or", negate(first), right)
      } else {
        binary("and", first, right)
      }
    };
    let mut test = self.condition(pc, binary("or", expr, Expr::Bool(true)));
    if self
      .retained_tests
      .as_ref()
      .is_some_and(|t| t.frame.is_some())
    {
      test.retain_frame();
    }
    Some(BranchStep::scoped(join, Stmt::If(test, yes, no)))
  }

  pub(super) fn literal_return(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
    body: &mut Vec<Stmt>,
  ) -> Option<BranchStep> {
    if let Some(step) = self.loaded_literal_return(pc, bounds, body) {
      return Some(step);
    }
    let jump = self.plain_jump_target(pc + 1)?;
    let always = jump == pc + 2
      || jump == pc + 3 && self.plain_jump_target(pc + 2) == Some(jump)
      || jump >= pc + 4
        && jump < bounds.end
        && self.plain_jump_target(jump - 1) == Some(jump)
        && self.ins(jump - 2)?.0.is_test();
    let plan = if always {
      None
    } else {
      Some(LiteralReturn::identify(self, pc, bounds)?)
    };
    let saved = self.attempt.checkpoint();
    let step = match plan {
      None => self.return_after_test(pc, bounds),
      Some(plan) => self.lower_literal_return(pc, bounds, plan, body),
    };
    if step.is_none() {
      self.attempt.restore(saved);
      if jump == pc + 2
        && self.retained_tests.is_none()
        && self.constant_test_sense(pc) == Some(true)
      {
        // Both outcomes fall through. Lua folds `not true` before
        // allocating the register, while `true or true` tests it.
        let expr = binary("or", negate(self.predicate(pc)?), Expr::Bool(true));
        let guard = self.condition(pc, expr);
        return Some(BranchStep::scoped(jump, Stmt::If(guard, vec![], vec![])));
      }
    }
    step
  }

  fn lower_literal_return(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
    mut plan: LiteralReturn,
    body: &mut Vec<Stmt>,
  ) -> Option<BranchStep> {
    let tail = plan.tail;
    let next = tail.return_pc + 1;
    let spelling = tail.spelling(self, bounds.depth)?;
    let frame = self.retained_tests.as_ref().and_then(|tests| tests.frame);
    let peak = frame
      .and_then(|f| f.skipped_reservation())
      .filter(|at| {
        (tail.jump + 1..tail.return_pc - 3).contains(at)
          || matches!(plan.exit, ExitValue::Mixed) && (plan.then_start..tail.jump - 2).contains(at)
      })
      .map(|_| usize::from(self.f.signature.stack) - 1)
      .filter(|&top| top > tail.result);
    let readable = self.retained_tests.is_some();
    if readable && matches!(plan.exit, ExitValue::Mixed) {
      return plan.mixed_returns(self, bounds, body, peak);
    }
    let mut predicate = plan.predicate(self, &plan.guard, bounds.depth)?;
    if self.plain_jump_target(plan.then_start).is_some() {
      let saved = self.attempt.checkpoint();
      if let Some((start, suffix)) = plan.skipped_test(self, bounds.depth) {
        if !readable {
          predicate = binary("and", predicate, suffix);
        }
        plan.then_start = start;
      } else {
        self.attempt.restore(saved);
      }
    }

    let operand = match plan.exit {
      ExitValue::Operand(slot) if readable => Some(slot),
      _ => None,
    };
    if operand.is_some_and(|r| r == tail.result || frame.is_none() && tail.jump == pc + 4) {
      let saved = self.attempt.checkpoint();
      if let Some(mut value) = plan.conjunction(self, bounds.depth, predicate.clone()) {
        if peak.is_some() {
          if predicate.reads().contains(tail.result) {
            let (expr, _, kept) = plan.inline_prefix(self, pc, body, value)?;
            body.truncate(kept);
            value = expr;
          }
          let value = Expr::RetainedInitializer(Box::new(value));
          return Some(BranchStep::scoped(next, tail.return_value(pc, peak, value)));
        }
        return Some(BranchStep::plain(next, tail.return_value(pc, None, value)));
      }
      self.attempt.restore(saved);
    }

    let yes = plan.then_arm(self, bounds)?;
    let predicate = if readable && operand.is_none() && predicate.reads().contains(tail.result) {
      let (expr, _, kept) = plan.inline_prefix(self, pc, body, predicate)?;
      body.truncate(kept);
      expr
    } else {
      predicate
    };
    // A jump into a skipped literal can return the tested operand
    // instead. A single guard can place the literal on fallthrough
    // and jump to the original arm, preserving the skipped call's
    // frame without allocating locals for its arguments.
    if peak.is_some()
      && operand.is_none()
      && matches!(plan.guard, GuardExpr::Test { .. })
      && !matches!(self.ins(plan.then_start), Some((Op::Jmp, ..)))
    {
      let test = self.condition(pc, predicate.inverted_test());
      let chosen = tail.return_value(tail.jump, None, spelling);
      return Some(BranchStep::scoped(next, Stmt::If(test, vec![chosen], yes)));
    }
    let fallback = if let Some(tested) = operand {
      if tested == tail.result {
        let (value, start, kept) = plan.inline_prefix(self, pc, body, predicate)?;
        let block = tail.test_once(self, pc, start..plan.then_start - 2, value, false, peak);
        body.truncate(kept);
        return Some(BranchStep::pair(
          next,
          [block, Stmt::locals(Registers::EMPTY, yes)],
        ));
      }
      let alias = tail.return_value(pc, Some(peak.unwrap_or(tail.result)), Expr::Reg(tested));
      if matches!(yes.as_slice(), [Stmt::Return { values, .. }]
        if matches!(values.as_slice(), [Expr::Reg(r)] if *r == tested))
      {
        return Some(BranchStep::scoped(next, alias));
      }
      alias
    } else {
      let value = if !readable {
        spelling
      } else if peak.is_some() {
        Expr::RetainedInitializer(Box::new(Expr::Bool(tail.truth)))
      } else {
        Expr::Bool(tail.truth)
      };
      tail.return_value(tail.jump, peak, value)
    };
    Some(BranchStep::scoped(
      next,
      Stmt::If(self.condition(pc, predicate), yes, vec![fallback]),
    ))
  }
}
