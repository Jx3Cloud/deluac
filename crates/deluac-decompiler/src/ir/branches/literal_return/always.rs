//! Lift guards whose paths reach the same return. Even if the result
//! is known, evaluating an operand can call Lua or overwrite a slot.
use super::{BranchStep, LiteralTail, RegionBounds};
use crate::bytecode::{Op, Operation, Test};
use crate::ir::{binary, negate, Expr, Lift, LocalScopeEnd, Stmt, UnaryOp};
use crate::registers::{slot, Registers};

impl Lift<'_> {
  pub(super) fn constant_test_sense(&self, pc: usize) -> Option<bool> {
    let (Op::Test, src, _, sense, _) = self.ins(pc)? else {
      return None;
    };
    let (Op::LoadNil | Op::LoadBool | Op::LoadK, dst, ..) = self.ins(pc.checked_sub(1)?)? else {
      return None;
    };
    (src == dst).then_some(sense != 0)
  }

  // A materialized boolean can overwrite the last reference in a
  // temporary. Keep the write but end its scope before either the next
  // lookup or a return reuses the slot. A second dead boolean in the
  // same slot cannot release another reference.
  pub(in crate::ir::branches) fn discarded_boolean(
    &self,
    pc: usize,
    end: usize,
    body: &mut Vec<Stmt>,
  ) -> Option<BranchStep> {
    let retained = self.retained_tests.as_ref()?;
    let Operation::Test(Test::Truth { register: r, .. }) = self.graph.at(pc)?.operation else {
      return None;
    };
    let next = self.plain_jump_target(pc + 1)?;
    if next < pc + 2
      || next > end
      || r < self.f.incoming_registers()
      || r + 1 != usize::from(self.f.signature.stack)
      || self.live_at(next).contains(r)
      || self.captured_at(pc).contains(r)
      || self.attempt.hidden_slots.contains(r)
    {
      return None;
    }
    if next != pc + 2
      && !(next == pc + 5
        && self.graph.lift(pc + 2).ok()?.boolean_load(true, false)? == r
        && self.constant_test_sense(pc + 3).is_some()
        && self.plain_jump_target(pc + 4) == Some(next))
    {
      return None;
    }
    let Stmt::Set(to, values) = body.last_mut()? else {
      return None;
    };
    let [value] = values.as_mut_slice() else {
      return None;
    };
    let span = to.range()?;
    if span.end != pc
      || to.as_slice() != [Expr::Reg(r)]
      || self.has_external_entry(span.start, next)
    {
      return None;
    }
    match value {
      Expr::Unary(UnaryOp::MaterializedNot, operand) if !operand.reads().contains(r) => {}
      Expr::Bool(_) if retained.frame.is_some() => {
        // When the previous operand already occupies the slot below
        // the test, let the rejoined argument keep the callee in place.
        if next == pc + 2
          && span.start > 0
          && self.graph.at(span.start - 1)?.value_destination() == r.checked_sub(1)
          && self.fixed_argument_call(next, end, r).is_some()
        {
          return None;
        }
        // A preceding test of the same slot can be the left operand
        // of "value or true". A nested declaration would allocate a
        // second slot instead of reusing the first one.
        if span.start >= 2
          && self.constant_test_sense(span.start - 2).is_some()
          && self.graph.at(span.start - 2)?.flow.reads.contains(r)
        {
          return None;
        }
      }
      _ => return None,
    }
    *value = Expr::RetainedInitializer(Box::new(std::mem::replace(value, Expr::Nil)));
    let local = Stmt::Locals(slot(r), vec![body.pop()?], LocalScopeEnd::BeforeReuse);
    Some(BranchStep::scoped(next, local))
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
    let write = Stmt::locals(slot(r), vec![init]);
    Some(Stmt::If(gate, vec![write], Vec::new()))
  }

  // A tested last operand and a trailing bare jump each have their
  // own polarity. Preserve both when reconstructing the conjunction.
  fn test_before_return(
    &mut self,
    pc: usize,
    then_pc: usize,
    first: Expr,
    result: usize,
    depth: usize,
  ) -> Option<Expr> {
    let extra = self.plain_jump_target(then_pc - 2) == Some(then_pc);
    let last = then_pc - 2 - usize::from(extra);
    if *self.next_control().get(pc + 2)? != last
      || !matches!(self.graph.at(last)?.operation, Operation::Test(_))
    {
      return None;
    }
    let mut right = negate(self.predicate_with_base(last, result)?);
    if last > pc + 2 {
      let (value, writes) = self.inline_operand(pc + 2, last, right, depth)?;
      if writes & Registers::below(result) != Registers::EMPTY {
        return None;
      }
      right = value;
    }
    // When the last literal jumps on truth, negating it can
    // reverse both the LOADBOOL and TEST instructions. Preserve
    // the disjunction that led both edges to the same return.
    Some(if extra && self.constant_test_sense(last) == Some(false) {
      binary(
        "and",
        binary("or", negate(first), negate(right)),
        Expr::Bool(true),
      )
    } else if extra {
      binary("or", binary("or", negate(first), right), Expr::Bool(true))
    } else if self.constant_test_sense(last) == Some(true)
      && self.constant_test_sense(pc) != Some(false)
    {
      binary("or", negate(first), right)
    } else {
      binary("and", first, right)
    })
  }

  // In "condition or true" both outcomes reach the same arm. Preserve
  // every evaluation in the condition, even when the else arm can go.
  pub(super) fn return_after_test(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
  ) -> Option<BranchStep> {
    let Operation::Test(_) = self.graph.at(pc)?.operation else {
      return None;
    };
    let then_pc = self.plain_jump_target(pc + 1)?;
    if then_pc < pc + 2 || then_pc >= bounds.end {
      return None;
    }
    let trailing = self.paired_literal_jump(pc, then_pc);
    let frame = self.retained_tests.as_ref().and_then(|tests| tests.frame);
    // Negating a loaded nil or false can fold it before the compiler
    // has allocated its slot. Leave that test to ordinary branch lifting.
    if frame.is_some() {
      if self
        .constant_test_sense(pc)
        .is_some_and(|sense| !sense || !trailing)
      {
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
    let bypass = self.bypasses_guard_tail(pc, then_pc);
    if bypass && self.retained_tests.is_some() {
      let reserve = frame?.skipped_reservation()?;
      if !(other..join).contains(&reserve) {
        return None;
      }
    }
    if trailing {
      let skipped = self.plain_jump_target(then_pc - 1)?;
      if skipped != other && Some(skipped) != self.plain_jump_target(other) {
        return None;
      }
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
    let expr = if trailing || bypass {
      let rest = if bypass && self.retained_tests.is_none() {
        self.skipped_disjunction(pc + 2, then_pc, bounds.depth, Some(other..join))?
      } else {
        Expr::Bool(true)
      };
      binary("or", negate(first), rest)
    } else if then_pc == pc + 2 {
      negate(first)
    } else if then_pc == pc + 3 && self.plain_jump_target(pc + 2) == Some(then_pc) {
      // Both edges jump to the then arm. The extra jump belongs
      // to the constant on the right of the conjunction.
      binary("and", first, Expr::Bool(true))
    } else {
      self.test_before_return(pc, then_pc, first, result, bounds.depth)?
    };
    let expr = if bypass || trailing && self.retained_tests.is_some() {
      expr
    } else {
      binary("or", expr, Expr::Bool(!trailing))
    };
    let mut test = self.condition(pc, expr);
    if frame.is_some() {
      test.retain_frame();
    }
    Some(BranchStep::scoped(join, Stmt::If(test, yes, no)))
  }

  // Both paths reach the same instruction after a single test,
  // a literal jump, or a final test with its own jump.
  pub(super) fn both_paths_rejoin(&self, pc: usize, jump: usize, end: usize) -> Option<bool> {
    Some(
      self.paired_literal_jump(pc, jump)
        || jump == pc + 2
        || jump == pc + 3 && self.plain_jump_target(pc + 2) == Some(jump)
        || jump >= pc + 4
          && jump < end
          && self.plain_jump_target(jump - 1) == Some(jump)
          && (self.ins(jump - 2)?.0.is_test()
            || jump >= pc + 5
              && self.ins(jump - 3)?.0.is_test()
              && self.plain_jump_target(jump - 2) == Some(jump)),
    )
  }

  pub(super) fn bypasses_guard_tail(&self, pc: usize, target: usize) -> bool {
    target >= pc + 5
      && self.plain_jump_target(pc + 2) == Some(target)
      && (self.retained_tests.is_none()
        && self.f.compiler.may_jump_on_true_literal
        && self
          .plain_jump_target(target - 1)
          .is_some_and(|exit| exit > target)
        || self
          .retained_tests
          .as_ref()
          .and_then(|t| t.frame)
          .and_then(|f| f.skipped_reservation())
          .is_some())
  }

  // In (a or true) or false the first test and the next jump
  // both reach the return. The last jump starts the untaken arm.
  pub(super) fn paired_literal_jump(&self, pc: usize, target: usize) -> bool {
    target == pc + 4
      && self.plain_jump_target(pc + 2) == Some(target)
      && self.plain_jump_target(pc + 3).is_some_and(|at| at > target)
  }
}
