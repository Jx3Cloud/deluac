//! Recover literal prefixes that determine the frame of a skipped
//! operand or the last argument of an already prepared call.
use super::{LiftedTest, RegionBounds};
use crate::bytecode::{Arity, Op, Operation};
use crate::ir::{binary, boolean, negate, Expr, Lift, OptimizationLevel, Stmt};
use crate::registers::{slot, Registers};

impl Lift<'_> {
  pub(in crate::ir) fn fixed_argument_call(
    &self,
    start: usize,
    end: usize,
    dst: usize,
  ) -> Option<usize> {
    let limit = end.min(start + crate::ir::guards::MAX_GUARD_SETUP);
    (start + 1..limit).find(|&pc| {
      let Some(step) = self.graph.at(pc) else {
        return false;
      };
      let (Operation::Call { arguments, .. } | Operation::TailCall { arguments, .. }) =
        step.operation
      else {
        return false;
      };
      matches!(arguments.count, Arity::Fixed(n) if n > 0 && arguments.first + n == dst + 1)
    })
  }

  // A zero-distance jump can be part of an argument. Splitting the
  // call there introduces a separate callee local and shifts every
  // argument. Keep the jump inside the final fixed argument instead.
  pub(super) fn literal_argument(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
  ) -> Option<(Stmt, usize)> {
    let start = pc + 1;
    let dst = self.graph.at(pc.checked_sub(1)?)?.value_destination()? + 1;
    let call = self.fixed_argument_call(start, bounds.end, dst)?;
    if dst >= usize::from(self.f.signature.stack)
      || self.has_external_entry(pc, call)
      || self.cuts_loop(pc, call)
    {
      return None;
    }
    self.try_lower(|lift| {
      let (value, writes) = lift.inline_operand(start, call, Expr::Reg(dst), bounds.depth)?;
      if !writes.contains(dst)
        || writes & (Registers::below(dst) | lift.captured_at(pc)) != Registers::EMPTY
        || writes & !slot(dst) & lift.live_at(call) != Registers::EMPTY
      {
        return None;
      }
      let prefix = binary("and", Expr::Bool(false), Expr::Bool(false));
      let expr = binary("or", prefix, value);
      Some((Stmt::assign(vec![Expr::Reg(dst)], vec![expr]), call))
    })
  }

  // Lua 5.1.2 can jump straight to the fallback in "false and f() or v".
  // A mistaken "if true or not f() then local t = v end" would end t's
  // lifetime before the next operand. The test and fallback must both
  // have produced their values in the result slot.
  pub(super) fn skipped_fallback(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
  ) -> Option<(Stmt, usize)> {
    let fallback = self.plain_jump_target(pc)?;
    if fallback < pc + 3 || fallback >= bounds.end {
      return None;
    }
    let dst = self.graph.value_destination(fallback)?;
    let exit = self.plain_jump_target(fallback - 1)?;
    if exit <= fallback || exit > bounds.end {
      return None;
    }
    // Comparisons select a boolean after the fallback. The fallback
    // itself can occupy several instructions before jumping over both
    // loads. An ordinary truth test jumps straight to the join.
    let join = if exit >= fallback + 3
      && self.plain_jump_target(exit - 2) == Some(exit + 1)
      && self.graph.lift(exit).ok()?.boolean_load(true, false) == Some(dst)
    {
      exit + 1
    } else if self.graph.value_destination(exit - 1) == Some(dst) {
      exit
    } else {
      return None;
    };
    // A bare local uses TESTSET instead of preparing a temporary.
    let staged = self.graph.value_destination(pc + 1) == Some(dst)
      || matches!(self.ins(fallback - 2), Some((Op::Test, r, ..)) if r == dst)
      || matches!(self.graph.at(pc + 1)?.operation, Operation::TestSet(test) if test.copy.destination == dst);
    // Reuse immediately after the arm can mark a branch-local
    // declaration whose scope ended before the next expression.
    if !staged
      || join > bounds.end
      || self.graph.value_destination(join) == Some(dst)
      || self.has_external_entry(pc, join)
      || self.cuts_loop(pc, join)
    {
      return None;
    }
    self.try_lower(|lift| {
      let Expr::Binary("or", test, value, _) =
        lift.skipped_boolean_operand(pc + 1, join, dst, bounds.depth)?
      else {
        return None;
      };
      let prefix = binary("and", Expr::Bool(false), *test);
      let expr = binary("or", prefix, *value);
      let assignment = Stmt::assign(vec![Expr::Reg(dst)], vec![expr]);
      Some((lift.track_choice(pc..join, assignment), join))
    })
  }

  // Older Lua 5.1 compilers may jump directly to a boolean load.
  // Later compilers can instead load and test that same boolean
  // before jumping over the operand and both final loads.
  pub(super) fn literal_jump_value(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
    guard: Option<&LiftedTest>,
  ) -> Option<(Stmt, usize)> {
    let tested = matches!(self.ins(pc), Some((Op::LoadBool, ..)));
    let (target, start, earlier) = if tested {
      (guard?.jump, pc + 3, None)
    } else if self.f.compiler.may_jump_on_true_literal {
      let first = self.plain_jump_target(pc)?;
      let second = self.plain_jump_target(pc + 1);
      if guard.is_some_and(|test| second.is_some() || test.jump != first) {
        return None;
      }
      (
        second.unwrap_or(first),
        pc + 1 + usize::from(second.is_some()),
        second.map(|_| first),
      )
    } else {
      return None;
    };
    let (Op::LoadBool, dst, _, skip, _) = self.ins(target)? else {
      return None;
    };
    let truth = skip == 0;
    let join = target + 1 + usize::from(!truth);
    let entry = guard.map_or(pc, |test| test.first);
    if join > bounds.end
      || join < start + 3
      || dst >= usize::from(self.f.signature.stack)
      || self.graph.lift(join - 2).ok()?.boolean_load(false, true)? != dst
      || self.graph.lift(join - 1).ok()?.boolean_load(true, false)? != dst
      || self.has_external_entry(entry, join)
      || self.cuts_loop(entry, join)
    {
      return None;
    }
    if tested
      && (self.graph.lift(pc).ok()?.boolean_load(truth, false)? != dst
        || !matches!(self.ins(pc + 1), Some((Op::Test, r, _, c, _)) if r == dst && c == usize::from(truth))
        || self.plain_jump_target(pc + 2)? != join)
    {
      return None;
    }
    if let Some(first) = earlier {
      // In readable output, follow a jump straight to the last
      // operand. Its original write still identifies the value slot.
      if first == start && self.optimization != OptimizationLevel::Roundtrip
        || first != start && !(join - 2..join).contains(&first)
      {
        return None;
      }
    }
    let operand =
      self.try_lower(|lift| lift.skipped_boolean_operand(start, join, dst, bounds.depth))?;
    let combine = |truth, a, b| binary(if truth { "or" } else { "and" }, a, b);
    let value = if let Some(guard) = guard {
      // NOT prevents forwarding an arbitrary tested operand through
      // TESTSET. When the test already consumed the converted literal,
      // the roundtrip pass must not insert a second test underneath it.
      let literal = if tested && self.retained_tests.is_none() {
        Expr::RetainedInitializer(Box::new(Expr::Bool(false)))
      } else {
        Expr::Bool(false)
      };
      let test = binary("and", guard.predicate.expr.clone(), literal);
      let forced = if truth { negate(test) } else { boolean(test) };
      combine(truth, forced, operand)
    } else if earlier == Some(start) {
      let prefix = combine(!truth, Expr::Bool(!truth), Expr::Bool(truth));
      combine(truth, prefix, operand)
    } else {
      let value = combine(truth, Expr::Bool(truth), operand);
      if let Some(first) = earlier {
        combine(first == join - 1, Expr::Bool(first == join - 1), value)
      } else {
        value
      }
    };
    let assignment = Stmt::assign(vec![Expr::Reg(dst)], vec![value]);
    Some((self.track_choice(entry..join, assignment), join))
  }
}
