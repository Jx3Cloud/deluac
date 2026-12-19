//! Decode the two ways Lua can skip the right operand of a literal.
//! A loaded literal is tested in place. An unconditional jump instead
//! selects one of two boolean loads immediately before RETURN.
use super::{scalar_return, BranchStep, ExitValue, LiteralReturn, LiteralTail, RegionBounds};
use crate::bytecode::{Op, Operation, Test};
use crate::ir::{binary, Condition, Expr, Lift, Stmt, UnaryOp};
use crate::registers::Registers;
use crate::structure::short_circuit::MAX_GUARD_TERMS;

impl LiteralTail {
  // JMP -> LOADBOOL, skipped expression, JMP -> RETURN, false, true, RETURN.
  pub(super) fn identify(lift: &Lift<'_>, jump: usize, return_pc: usize) -> Option<Self> {
    if !lift.f.compiler.may_jump_on_true_literal || jump + 4 >= return_pc {
      return None;
    }
    let dest = lift.plain_jump_target(jump)?;
    let (Op::Return, result, 2, ..) = lift.ins(return_pc)? else {
      return None;
    };
    if result >= usize::from(lift.f.signature.stack)
      || !(return_pc - 2..return_pc).contains(&dest)
      || lift.plain_jump_target(return_pc - 3) != Some(return_pc)
      || lift
        .graph
        .lift(return_pc - 2)
        .ok()?
        .boolean_load(false, true)?
        != result
      || lift
        .graph
        .lift(return_pc - 1)
        .ok()?
        .boolean_load(true, false)?
        != result
    {
      return None;
    }
    Some(Self {
      jump,
      return_pc,
      result,
      truth: dest == return_pc - 1,
    })
  }

  // Even a skipped operand is needed for exact recompilation. Its
  // short-circuit terms may use the same two loads or bypass both.
  pub(super) fn spelling(&self, lift: &mut Lift<'_>, depth: usize) -> Option<Expr> {
    self.spelling_for_exit(lift, depth, None)
  }

  pub(super) fn spelling_for_exit(
    &self,
    lift: &mut Lift<'_>,
    depth: usize,
    exit: Option<ExitValue>,
  ) -> Option<Expr> {
    let mut first = self.jump + 1;
    let mut operands = Vec::new();
    let skip_end = self.return_pc - 3;
    for _ in 0..MAX_GUARD_TERMS {
      if first >= skip_end {
        return None;
      }
      if let Some(jump) = lift
        .plain_jump_target(first)
        .filter(|dest| (self.return_pc - 2..self.return_pc).contains(dest))
      {
        let truth = jump == self.return_pc - 1;
        operands.push((truth, Expr::Bool(truth)));
        first += 1;
        continue;
      }
      let test = *lift.next_control().get(first)?;
      if test + 2 >= skip_end || lift.plain_jump_target(test + 1) != Some(self.return_pc) {
        break;
      }
      let (source, truth) = match lift.graph.at(test)?.operation {
        Operation::TestSet(t) if t.copy.destination == self.result => {
          (t.copy.source, t.jump_on_truthy()?)
        }
        Operation::Test(Test::Truth {
          register,
          jump_on_truthy,
        }) if register == self.result => (register, jump_on_truthy),
        _ => break,
      };
      let operand = if test == first {
        Expr::Reg(source)
      } else {
        let (operand, writes) = lift.inline_operand(first, test, Expr::Reg(source), depth)?;
        if !writes.contains(source) || writes & Registers::below(self.result) != Registers::EMPTY {
          return None;
        }
        operand
      };
      operands.push((truth, operand));
      first = test + 2;
    }
    let (mut skipped, written) =
      lift.inline_operand(first, skip_end, Expr::Reg(self.result), depth)?;
    if !written.contains(self.result) || written & Registers::below(self.result) != Registers::EMPTY
    {
      return None;
    }
    for (truth, operand) in operands.into_iter().rev() {
      skipped = binary(if truth { "or" } else { "and" }, operand, skipped);
    }

    // In Lua 5.1.2, negating the entire expression cancels pending
    // TESTSET copies. If the guard jumps to the literal loads, keep
    // that negation outside so a failed test cannot supply nil.
    if matches!(exit, Some(ExitValue::Literal)) {
      if let Expr::Unary(op @ UnaryOp::MaterializedNot, value) = skipped {
        let inner = binary(
          if self.truth { "and" } else { "or" },
          Expr::Bool(!self.truth),
          *value,
        );
        return Some(Expr::Unary(op, Box::new(inner)));
      }
    }
    Some(binary(
      if self.truth { "or" } else { "and" },
      Expr::Bool(self.truth),
      skipped,
    ))
  }
}

impl Lift<'_> {
  // A nil tested in the result slot is a temporary even when Lua 5.1
  // omits its initial LOADNIL. Both the declaration pass and the guard
  // must agree on the first free register.
  pub(in crate::ir) fn tested_nil_slot(&self, pc: usize) -> Option<usize> {
    let (Op::Test, r, _, 0, _) = self.ins(pc)? else {
      return None;
    };
    if r < self.f.incoming_registers() || r >= usize::from(self.f.signature.stack) {
      return None;
    }
    if pc == 0 {
      if self.f.compiler.entry_nils != crate::dialect::EntryNils::Implicit
        || self.loop_headers().contains_key(&0)
        || self.has_edge(1..self.f.code.len(), 0..1)
      {
        return None;
      }
    } else if !matches!(self.ins(pc - 1), Some((Op::LoadNil, dst, end, ..)) if dst == r && end == r)
    {
      return None;
    }
    let jump = self.plain_jump_target(pc + 1)?;
    // A zero-length arm reuses the tested slot immediately. A
    // plain nil condition can emit LOADFALSE instead of LOADNIL.
    if jump == pc + 2 {
      return matches!(self.ins(jump)?, (Op::LoadBool, dst, ..) if dst == r).then_some(r);
    }
    if jump < pc + 2 || self.f.compiler.entry_nils != crate::dialect::EntryNils::Implicit {
      return None;
    }
    let ret = match self.ins(jump)? {
      // A threaded jump skips both boolean loads.
      (Op::Return, ..)
        if self.graph.lift(jump - 1).ok()?.boolean_load(true, false) == Some(r)
          && self.graph.lift(jump - 2).ok()?.boolean_load(false, true) == Some(r) =>
      {
        jump
      }
      // Otherwise the branch tests the new literal in the same slot.
      (Op::LoadBool, dst, ..)
        if dst == r && matches!(self.ins(jump + 1), Some((Op::Test, src, ..)) if src == r) =>
      {
        self.plain_jump_target(jump + 2)?
      }
      _ => return None,
    };
    matches!(self.ins(ret)?, (Op::Return, slot, 2, ..) if slot == r).then_some(r)
  }

  // A bare jump can also start the return after an unconditional
  // exit. Keep its skipped expression when it reserves the frame.
  pub(in crate::ir::branches) fn skipped_literal_return(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
  ) -> Option<(Stmt, usize)> {
    if !self.f.compiler.may_jump_on_true_literal {
      return None;
    }
    let target = self.plain_jump_target(pc)?;
    let (Op::LoadBool, _, b @ 0..=1, ..) = self.ins(target)? else {
      return None;
    };
    let ret = target + 2 - b;
    if ret >= bounds.end || ret <= pc + 4 {
      return None;
    }
    let exact = self.optimization == crate::source::OptimizationLevel::Roundtrip
      && self.retained_tests.is_none();
    let peak = self
      .retained_tests
      .as_ref()
      .and_then(|tests| tests.frame)
      .and_then(|f| f.skipped_reservation())
      .filter(|peak| (pc + 1..ret).contains(peak));
    if !exact && peak.is_none() {
      return None;
    }
    let mut start = pc;
    if let Some(first) = LiteralReturn::first_return(self, pc + 1, ret.saturating_sub(6)) {
      if bounds.arm_target(self.plain_jump_target(first + 1)?) != ret + 1 {
        return None;
      }
      start = first + 2;
    }
    let tail = LiteralTail::identify(self, start, ret)?;
    if self.plain_jump_target(start)? != target
      || self.has_external_entry(pc, ret + 1)
      || self.cuts_loop(pc, ret + 1)
    {
      return None;
    }
    let saved = self.attempt.checkpoint();
    let result = (|| {
      let expr = tail.spelling(self, bounds.depth)?;
      let fallback = tail.return_value(start, None, expr);
      if start == pc || !exact && peak.is_none_or(|at| at >= start) {
        return Some((fallback, ret + 1));
      }
      if !exact {
        let top = usize::from(self.f.signature.stack) - 1;
        if top < 200 && top > tail.result {
          let kept = Expr::RetainedInitializer(Box::new(Expr::Bool(tail.truth)));
          return Some((tail.return_value(start, Some(top), kept), ret + 1));
        }
      }
      let mut condition = Expr::Bool(false);
      let mut from = pc + 1;
      if let Some(plan) = LiteralReturn::guard(self, pc, tail) {
        if plan.then_start > from {
          condition = plan.predicate(self, &plan.guard, bounds.depth)?;
          from = plan.then_start;
        }
      }
      let then = self.region(from, start - 1, bounds.depth + 1, bounds.loop_exit)?;
      if !matches!(then.last(), Some(Stmt::Return { .. })) {
        return None;
      }
      Some((
        Stmt::If(Condition::synthetic(condition), then, vec![fallback]),
        ret + 1,
      ))
    })();
    if result.is_none() {
      self.attempt.restore(saved);
    }
    result
  }

  // On compilers which load the literal, the TEST and the skipped
  // operand share its destination. A captured local cannot borrow it.
  pub(super) fn loaded_literal_return(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
    body: &mut Vec<Stmt>,
  ) -> Option<BranchStep> {
    let Operation::Test(Test::Truth {
      register,
      jump_on_truthy,
    }) = self.graph.at(pc)?.operation
    else {
      return None;
    };
    let Stmt::Set(targets, values) = body.last()? else {
      return None;
    };
    let ([Expr::Reg(dst)], [value]) = (targets.as_slice(), values.as_slice()) else {
      return None;
    };
    if pc <= bounds.start
      || *dst != register
      || register < self.f.incoming_registers()
      // In 5.4 and later the implicit return records local declarations.
      || self.retained_tests.is_none() && self.f.final_local_count().is_some_and(|n| register < n)
      || targets.range()? != &(pc - 1..pc)
    {
      return None;
    }
    let literal = match value {
      Expr::RetainedInitializer(value) => value.as_ref(),
      v => v,
    };
    let truth = match literal {
      Expr::Nil => false,
      Expr::Bool(b) => *b,
      Expr::K(i) => !matches!(
        self.f.constants.get(*i)?,
        crate::func::Constant::Nil | crate::func::Constant::Bool(false)
      ),
      _ => return None,
    };
    if truth != jump_on_truthy {
      return None;
    }
    let ret = self.plain_jump_target(pc + 1)?;
    if ret <= pc + 2
      || ret >= bounds.end
      || !matches!(self.ins(ret)?, (Op::Return, result, 2, ..) if result == register)
      || self.captured_at(pc).contains(register)
      || self.cuts_loop(pc - 1, ret + 1)
      || self.has_external_entry(pc - 1, ret + 1)
    {
      return None;
    }
    let saved = self.attempt.checkpoint();
    let skipped = self
      .inline_operand(pc + 2, ret, Expr::Reg(register), bounds.depth)
      .filter(|(value, writes)| {
        writes.contains(register)
          && *writes & Registers::below(register) == Registers::EMPTY
          && value.reads() & !Registers::below(register) == Registers::EMPTY
      });
    let Some((rhs, _)) = skipped else {
      self.attempt.restore(saved);
      return None;
    };
    // Lua 5.1.2 jumps over the right side of "false and x" and
    // "true or x". A loaded boolean and a TEST can instead describe
    // an update of the local. Keep it when the operand needs no frame.
    if self.retained_tests.is_none()
      && self.f.compiler.may_jump_on_true_literal
      && matches!(literal, Expr::Bool(_))
      && matches!(
        rhs,
        Expr::Reg(_) | Expr::RetainedLocal(_) | Expr::Bool(_) | Expr::Nil | Expr::K(_)
      )
    {
      let test = Expr::RetainedLocal(register);
      let update = binary(if truth { "or" } else { "and" }, test.clone(), rhs);
      body.push(Stmt::assign(vec![Expr::Reg(register)], vec![update]).at_operands(pc..ret));
      return Some(BranchStep::plain(
        ret + 1,
        scalar_return(register, ret, ret, test),
      ));
    }
    let value = if self
      .retained_tests
      .as_ref()
      .is_some_and(|state| state.frame.is_none())
    {
      literal.clone()
    } else {
      binary(if truth { "or" } else { "and" }, literal.clone(), rhs)
    };
    body.pop();
    Some(BranchStep::plain(
      ret + 1,
      scalar_return(register, pc - 1, ret, value),
    ))
  }
}
