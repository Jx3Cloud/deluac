//! Reconstruct short-circuit expressions that return the selected Lua value.
use super::branches::BranchStep;
use super::guards::invert_guard;
use super::lowering::RegionBounds;
use super::{
  binary, boolean, negate, regs, retain_local_operand, Expr, Lift, LocalScopeEnd,
  OptimizationLevel, Stmt, UnaryOp,
};
use crate::bytecode::{Arity, Op, Operation, Store};
use crate::func::boolean::literal_boolean_tail;
use crate::pass::Plan;
use crate::registers::{range, slot, Registers};
use crate::simplify::PlanChoiceArm;

pub(crate) fn logical_terms<'a>(value: &'a Expr, operator: &str, out: &mut Vec<&'a Expr>) {
  if let Expr::Binary(op, left, right, _) = value {
    if *op == operator {
      logical_terms(left, operator, out);
      logical_terms(right, operator, out);
      return;
    }
  }
  out.push(value);
}

// Both paths can end with "not tail", with one path also rejecting
// an earlier condition. Split "not (reject or tail)" at that shared
// test without coercing the value of the preceding "and" operand.
fn prefix_before_shared_not(extended: &Expr, shared: &Expr) -> Option<Expr> {
  let (Expr::Binary("and", head, last, _), Expr::Unary(UnaryOp::Not, suffix)) = (extended, shared)
  else {
    return None;
  };
  let Expr::Unary(UnaryOp::Not, expression) = last.as_ref() else {
    return None;
  };
  let Expr::Binary("or", reject, rest, _) = expression.as_ref() else {
    return None;
  };
  (rest == suffix).then(|| {
    binary(
      "and",
      head.as_ref().clone(),
      negate(reject.as_ref().clone()),
    )
  })
}

// The two lifts can disagree about whether a register must stay
// bound. Keep the stronger constraint wherever the same operand is
// used, including inside a comparison. Other differences still reject
// the merge, even when the printed expressions would look alike.
fn merge_operand(left: &Expr, right: &mut Expr) -> bool {
  use Expr::*;
  if let Some(binding) = left.common_binding(right) {
    *right = binding;
    return true;
  }
  match (left, right) {
    (Binary(op, a, b, base), Binary(other, x, y, slot)) => {
      op == other && base == slot && merge_operand(a, x) && merge_operand(b, y)
    }
    (Unary(op, a), Unary(other, b)) => op == other && merge_operand(a, b),
    (Field(a, b), Field(x, y)) => merge_operand(a, x) && merge_operand(b, y),
    (a, b) => a == b,
  }
}

// Walk the fallback backwards so grouping of repeated operators
// need not match the longer path. The remaining terms form the prefix.
fn strip_shared_terms(whole: &mut Vec<&Expr>, operator: &str, fallback: &mut Expr) -> Option<()> {
  if let Expr::Binary(op, a, b, _) = fallback {
    if *op == operator {
      strip_shared_terms(whole, operator, b)?;
      return strip_shared_terms(whole, operator, a);
    }
  }
  merge_operand(whole.pop()?, fallback).then_some(())
}

// Both branches reach the same fallback. Factor out a common tail
// before splitting a chain of repeated operators. The prefix keeps
// its evaluation order and laziness.
pub(crate) fn shared_choice(
  test: &Expr,
  extended: &Expr,
  shared: &Expr,
  positive: bool,
) -> Option<Expr> {
  let Expr::Binary(operator @ ("or" | "and"), head, tail, _) = extended else {
    return None;
  };
  // One path can enter the other at the middle operand of
  // "predicate and value or fallback". Rejoin the test before
  // the value so both paths use the same operand frame.
  if let Expr::Binary(op, value, fallback, _) = shared {
    if op == operator && matches!(&**head, Expr::Binary(inner @ ("or" | "and"), ..) if inner != op)
    {
      let mut last = fallback.as_ref().clone();
      if merge_operand(tail, &mut last) {
        if let Some(first) = shared_choice(test, head, value, positive) {
          return Some(binary(operator, first, last));
        }
      }
    }
  }
  let mut fallback = shared.clone();
  let prefix = if let Some(prefix) = prefix_before_shared_not(extended, shared) {
    prefix
  } else {
    let mut whole = Vec::new();
    logical_terms(extended, operator, &mut whole);
    strip_shared_terms(&mut whole, operator, &mut fallback)?;
    let (head, rest) = whole.split_first()?;
    rest.iter().fold((*head).clone(), |left, right| {
      binary(operator, left, (*right).clone())
    })
  };
  let gate = if (*operator == "or") == positive {
    test.clone()
  } else {
    invert_guard(test.clone())
  };
  let op = if *operator == "or" { "and" } else { "or" };
  Some(binary(operator, binary(op, gate, prefix), fallback))
}

// A false fallback can normalize nil or false. Every truthy result must
// already be true, since the original bytecode writes a boolean literal.
fn truthy_result_is_true(value: &Expr) -> bool {
  match value {
    Expr::Binary("and", _, right, _) => truthy_result_is_true(right),
    Expr::Binary("or", left, right, _) => {
      truthy_result_is_true(left) && truthy_result_is_true(right)
    }
    _ => value.is_boolean(),
  }
}

impl Lift<'_> {
  pub(super) fn scoped_field_assignment(
    &self,
    pc: usize,
    end: usize,
    first: usize,
    last: usize,
  ) -> Option<(usize, [Stmt; 2])> {
    let count = last.checked_sub(first)? + 1;
    let receiver = last + 1;
    let limit = usize::from(self.f.signature.stack);
    let load = pc + usize::from(matches!(self.ins(pc), Some((Op::LoadNil, ..))));
    let (op, loaded, index, _, constant) = self.ins(load)?;
    let mut source = match op {
      Op::GetUpval if index < usize::from(self.f.signature.upvalues) => Expr::Up(index),
      Op::GetGlobal if constant < self.f.constants.len() => Expr::Global(constant),
      _ => return None,
    };
    // A call can produce the temporary receiver. All lookups must
    // then share its single result before the next frame reuses it.
    let mut fields = load + 1;
    if matches!(self.ins(load + 2), Some((Op::Call, into, 2, 2, _)) if into == receiver) {
      let arg = match self.ins(load + 1)? {
        (Op::LoadK, into, _, _, index)
          if into == receiver + 1 && index < self.f.constants.len() =>
        {
          Expr::K(index)
        }
        (Op::Move, into, from, ..) if into == receiver + 1 && from < first => {
          Expr::RetainedLocal(from)
        }
        _ => return None,
      };
      source = Expr::Call(Box::new(source), vec![arg], receiver);
      fields += 2;
    }
    let copies = fields + count;
    let after = copies + count - 1;
    if count < 2 || loaded != receiver || receiver + count > limit || after > end {
      return None;
    }

    // Each field is evaluated into a temporary above the receiver, except
    // the last field, which can write directly into its destination.
    let values = (0..count)
      .map(|offset| {
        let (Op::GetTable, dst, table, key, _) = self.ins(fields + offset)? else {
          return None;
        };
        let expected = if offset + 1 == count {
          last
        } else {
          receiver + 1 + offset
        };
        let constant = key.checked_sub(256)?;
        (dst == expected && table == receiver && constant < self.f.constants.len()).then(|| {
          Expr::Field(
            Box::new(Expr::RetainedLocal(receiver)),
            Box::new(Expr::K(constant)),
          )
        })
      })
      .collect::<Option<Vec<_>>>()?;
    if !(first..last).rev().enumerate().all(|(offset, dst)| {
      matches!(self.ins(copies + offset), Some((Op::Move, to, from, ..))
        if to == dst && from == receiver + 1 + dst - first)
    }) || self.live_at(after) & range(receiver, receiver + count) != Registers::EMPTY
      || self.captured_at(pc) & range(first, receiver + count) != Registers::EMPTY
      || self.has_external_entry(pc, after)
    {
      return None;
    }

    let reserve = Stmt::assign(
      regs(first, count),
      vec![Expr::RetainedInitializer(Box::new(Expr::Nil))],
    );
    let statements = vec![
      Stmt::assign(vec![Expr::Reg(receiver)], vec![source]),
      Stmt::assign((first..=last).map(Expr::RetainedLocal).collect(), values),
    ];
    Some((
      after,
      [
        reserve,
        Stmt::Locals(slot(receiver), statements, LocalScopeEnd::BeforeReuse),
      ],
    ))
  }

  // Different edges can reach a boolean literal through forwarding jumps.
  // LOADBOOL can itself skip the literal for the opposite result.
  fn bool_arm(&self, start: usize, end: usize) -> Option<(usize, bool, usize, bool)> {
    let forward = |mut pc: usize| -> Option<usize> {
      for _ in 0..8 {
        if pc >= end || self.ins(pc)?.0 != Op::Jmp {
          return Some(pc);
        }
        let next = self.target(pc)?;
        if next <= pc || next > end {
          return Some(pc);
        }
        pc = next;
      }
      None
    };
    let pc = forward(start)?;
    if pc >= end {
      return None;
    }
    let (op, reg, value, skip, _) = self.ins(pc)?;
    if op != Op::LoadBool || reg >= self.f.signature.stack as usize {
      return None;
    }
    let join = forward(pc + 1 + usize::from(skip != 0))?;
    (join <= end).then_some((reg, value != 0, join, pc == start && skip == 0))
  }

  pub(super) fn guarded_nil_value(
    &mut self,
    first: usize,
    end: usize,
    depth: usize,
  ) -> Option<(usize, Stmt)> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let (Op::Test, tested, ..) = self.ins(first)? else {
      return None;
    };
    let fallback = self.plain_jump_target(first + 1)?;
    let (Op::LoadNil, dst, last, ..) = self.ins(fallback)? else {
      return None;
    };
    let join = fallback + 1;
    let tail = fallback.checked_sub(2)?;
    let start = first + 2;
    // Both false edges select the same nil. The truthy edge carries
    // the prepared value into the test that consumes the result.
    if tested >= dst
      || dst != last
      || tail <= start
      || join >= end
      || !matches!(self.ins(tail), Some((Op::Test, register, _, 1, _)) if register == dst)
      || self.plain_jump_target(tail + 1) != Some(join)
      || !matches!(self.ins(join), Some((Op::Test, register, ..)) if register == dst)
      || !matches!(self.ins(start), Some((Op::GetUpval | Op::GetGlobal | Op::GetTable, into, ..)) if into == dst)
      || self.has_external_entry(first, join)
    {
      return None;
    }
    let (value, written) = self.inline_operand(start, tail, Expr::Reg(dst), depth)?;
    if written & self.captured_at(start) != Registers::EMPTY
      || (written & !slot(dst)) & self.live_at(join) != Registers::EMPTY
    {
      return None;
    }
    let guard = self.predicate_with_base(first, dst)?;
    let value = binary("or", binary("and", guard, value), Expr::Nil);
    Some((join, Stmt::assign(vec![Expr::Reg(dst)], vec![value])))
  }

  // Some Lua 5.1 compilers thread a truthy operand directly to the
  // join, bypassing the literal boolean tail. Preserve that operand's
  // value. Only the last term is converted to true or false.
  pub(super) fn guarded_boolean_tail(
    &mut self,
    first: usize,
    fall: usize,
    jump: usize,
    end: usize,
    depth: usize,
    condition: &Expr,
  ) -> Option<(usize, Stmt)> {
    let tail = jump.checked_sub(3)?;
    if tail <= fall + 1 || jump >= end || self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let join = jump + 4;
    if join > end {
      return None;
    }
    // Lua 5.1.2 can thread the first test past the literal true.
    // Distinguish "(a and b) or true" from "a or (b and true)" by
    // which outcome reaches the join and which jumps to the true load.
    let conjunction = self.f.compiler.may_jump_on_true_literal
      && self.plain_jump_target(tail + 1) == Some(join)
      && self.plain_jump_target(tail + 2) == Some(join - 1)
      && self.plain_jump_target(jump + 1) == Some(join);
    let dst = if conjunction {
      let dst = self.graph.lift(jump).ok()?.boolean_load(false, false)?;
      if !matches!(self.ins(tail), Some((Op::Test, reg, 0, 1, _)) if reg == dst)
        || self.graph.lift(jump + 2).ok()?.boolean_load(false, true) != Some(dst)
        || self.graph.lift(jump + 3).ok()?.boolean_load(true, false) != Some(dst)
      {
        return None;
      }
      dst
    } else {
      let (dst, target) = literal_boolean_tail(&self.f.code, tail)?;
      if target != join {
        return None;
      }
      dst
    };
    let test = self.next_guard_test(fall, tail)?;
    if !matches!(self.ins(test), Some((Op::Test, source, 0, sense, _))
      if source == dst && sense == usize::from(!conjunction))
      || self.plain_jump_target(test + 1)? != join
      || self.has_external_entry(first, join)
    {
      return None;
    }
    let (selected, writes) = self.inline_operand(fall, test, Expr::Reg(dst), depth)?;
    let (last, scratch) = if conjunction {
      let operand = self.inline_operand(test + 2, tail, Expr::Reg(dst), depth)?;
      if !operand.1.contains(dst) {
        return None;
      }
      operand
    } else {
      self.inline_guard_operand(test + 2, tail, depth)?
    };
    if !writes.contains(dst)
      || (writes | scratch) & (self.captured_at(fall) | (self.live_at(join) & !slot(dst)))
        != Registers::EMPTY
      || writes & !slot(dst) & self.live_at(test + 2) != Registers::EMPTY
    {
      return None;
    }
    let guard = if fall == first + 2 {
      self.predicate_with_base(first, dst)?
    } else {
      condition.clone()
    };
    let terms = if conjunction {
      binary("or", binary("and", selected, last), Expr::Bool(true))
    } else {
      binary("or", selected, binary("and", last, Expr::Bool(true)))
    };
    let value = binary("or", binary("and", guard, terms), Expr::Bool(false));
    Some((join, Stmt::assign(vec![Expr::Reg(dst)], vec![value])))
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
    let end = bounds.end.min(start + super::guards::MAX_GUARD_SETUP);
    let call = (start + 1..end).find(|&p| {
      let Some(step) = self.graph.at(p) else {
        return false;
      };
      let (Operation::Call { arguments, .. } | Operation::TailCall { arguments, .. }) =
        step.operation
      else {
        return false;
      };
      matches!(arguments.count, Arity::Fixed(n) if n > 0 && arguments.first + n == dst + 1)
    })?;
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

  // Older Lua 5.1 compilers can jump from a constant directly to
  // either half of a LOADBOOL pair. The skipped operand can still
  // determine the constant pool and frame size. The boolean write
  // can release a reference before a later callback.
  pub(super) fn literal_jump_value(
    &mut self,
    pc: usize,
    bounds: &RegionBounds,
    guard: Option<(usize, &Expr)>,
  ) -> Option<(Stmt, usize)> {
    let first = self.plain_jump_target(pc)?;
    let second = self.plain_jump_target(pc + 1);
    let start = pc + 1 + usize::from(second.is_some());
    let target = second.unwrap_or(first);
    let (Op::LoadBool, dst, _, skip, _) = self.ins(target)? else {
      return None;
    };
    let join = target + 1 + usize::from(skip != 0);
    let entry = guard.map_or(pc, |(at, _)| at);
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
    let combine = |truth, a, b| binary(if truth { "or" } else { "and" }, a, b);
    let truth = skip == 0;
    if second.is_some() {
      // In readable output, follow a jump straight to the last
      // operand. Its original write still identifies the value slot.
      if guard.is_some()
        || first == start && self.optimization != OptimizationLevel::Roundtrip
        || first != start && !(join - 2..join).contains(&first)
      {
        return None;
      }
    }
    let operand =
      self.try_lower(|lift| lift.skipped_boolean_operand(start, join, dst, bounds.depth))?;
    let value = if let Some((_, guard)) = guard {
      // Both the failed test and the literal jump select the same
      // LOADBOOL. NOT prevents the compiler from forwarding an
      // arbitrary tested operand through TESTSET on that edge.
      let test = binary("and", guard.clone(), Expr::Bool(false));
      let forced = if truth { negate(test) } else { boolean(test) };
      combine(truth, forced, operand)
    } else if second.is_some() && first == start {
      let prefix = combine(!truth, Expr::Bool(!truth), Expr::Bool(truth));
      combine(truth, prefix, operand)
    } else {
      let value = combine(truth, Expr::Bool(truth), operand);
      if second.is_some() {
        combine(first == join - 1, Expr::Bool(first == join - 1), value)
      } else {
        value
      }
    };
    let assignment = Stmt::assign(vec![Expr::Reg(dst)], vec![value]);
    Some((self.track_choice(entry..join, assignment), join))
  }

  // In a double negation, earlier operands branch directly to a
  // boolean load. The last operand instead runs both NOTs and jumps
  // past the pair of loads. Both paths define the same result.
  pub(super) fn coerced_choice(
    &mut self,
    first: usize,
    fall: usize,
    jump: usize,
    end: usize,
    depth: usize,
    guard: &Expr,
  ) -> Option<(usize, Stmt)> {
    let (Op::LoadBool, dst, _, skip, _) = self.ins(jump)? else {
      return None;
    };
    let join = jump + 1 + usize::from(skip != 0);
    if join > end
      || join < fall + 5
      || dst >= self.f.signature.stack as usize
      || self.plain_jump_target(join - 3) != Some(join)
      || self.graph.lift(join - 2).ok()?.boolean_load(false, true)? != dst
      || self.graph.lift(join - 1).ok()?.boolean_load(true, false)? != dst
      || self.has_external_entry(first, join)
    {
      return None;
    }
    let (Op::Not, result, reg, ..) = self.ins(join - 4)? else {
      return None;
    };
    let (Op::Not, temp, input, ..) = self.ins(join - 5)? else {
      return None;
    };
    if result != dst || temp != reg {
      return None;
    }
    let (operand, written) = if reg == dst + 1 && fall == join - 5 && input <= dst {
      // NOT stages its result above the destination, so the last
      // operand must already be bound, including the old destination.
      (Expr::RetainedLocal(input), Registers::EMPTY)
    } else {
      self.inline_operand(fall, join - 5, Expr::Reg(input), depth)?
    };
    // Keep simple operands on the existing register-preserving path.
    // Pulling a named slot into this expression can erase its declaration.
    if self.optimization == OptimizationLevel::Roundtrip
      && (written == Registers::EMPTY && !matches!(operand, Expr::RetainedLocal(_))
        || operand.is_boolean()
        || matches!(operand, Expr::Closure { .. }))
    {
      return None;
    }
    if (written | slot(reg)) & (self.captured_at(fall) | (self.live_at(join) & !slot(dst)))
      != Registers::EMPTY
    {
      return None;
    }
    let cond = if first + 2 == fall {
      self.predicate_with_base(first, dst.max(reg))?
    } else {
      guard.clone()
    };
    let value = if skip == 0 {
      binary("or", invert_guard(cond), operand)
    } else {
      binary("and", cond, operand)
    };
    Some((
      join,
      Stmt::assign(vec![Expr::Reg(dst)], vec![boolean(value)])
        .with_write_origin(self.write_origin(first..join, slot(reg), Some(dst))),
    ))
  }

  pub(super) fn boolean_value(
    &self,
    first: usize,
    fall: usize,
    jump: usize,
    end: usize,
    cond: &Expr,
  ) -> Option<(usize, Stmt)> {
    if first + 2 < fall {
      if let Some(value) = self.literal_boolean_value(first, fall - 2, end, Some(cond)) {
        return Some(value);
      }
    }
    if let Some(value) = self.boolean_with_local_fallback(first, fall, jump, end, cond) {
      return Some(value);
    }
    let (reg, on_fall, join, direct_fall) = self.bool_arm(fall, end)?;
    let (other, on_jump, exit, direct_jump) = self.bool_arm(jump, end)?;
    if reg != other || join != exit {
      return None;
    }
    // Two ordinary assignments can write straight into a local.
    // Leave them to the choice pass, which knows if a boolean
    // conversion would use an observable slot above the local.
    if self.optimization == OptimizationLevel::Readable
      && direct_fall
      && direct_jump
      && jump == fall + 2
      && join == jump + 1
      && self.plain_jump_target(fall + 1) == Some(join)
    {
      return None;
    }
    // A separate result slot can sit above locals used by a single test.
    let cond = if first + 2 == fall {
      self.predicate_with_base(first, reg)?
    } else {
      cond.clone()
    };
    if self.optimization == OptimizationLevel::Roundtrip && direct_fall {
      // An explicit assignment can also leave two direct writes. The
      // skipped false/true pair distinguishes a short circuit with a
      // literal last operand, possibly coerced to a boolean.
      let literal_tail = join == fall + 4
        && self.plain_jump_target(fall + 1) == Some(join)
        && matches!(self.ins(fall + 2), Some((Op::LoadBool, dst, 0, 1, _)) if dst == reg)
        && matches!(self.ins(fall + 3), Some((Op::LoadBool, dst, 1, 0, _)) if dst == reg)
        && !self.has_external_entry(first, join);
      if literal_tail && jump == fall + 2 && on_fall {
        let value = boolean(binary("and", cond, Expr::Bool(true)));
        return Some((join, Stmt::assign(vec![Expr::Reg(reg)], vec![value])));
      }
      if direct_jump {
        if !literal_tail || jump != fall + 3 {
          return None;
        }
        // Negating a conjunction with a falsy last operand leaves a
        // true load on both paths. Keep evaluation of the guard itself.
        let value = if on_fall {
          negate(binary("and", cond, Expr::Nil))
        } else {
          let choice = invert_guard(cond);
          let coerced = !truthy_result_is_true(&choice);
          let value = binary("or", choice, Expr::Bool(false));
          if coerced {
            boolean(value)
          } else {
            value
          }
        };
        return Some((join, Stmt::assign(vec![Expr::Reg(reg)], vec![value])));
      }
    }
    if on_fall == on_jump {
      return None;
    }
    let value = if on_fall { cond } else { negate(cond) };
    Some((
      join,
      Stmt::assign(vec![Expr::Reg(reg)], vec![boolean(value)]),
    ))
  }

  pub(super) fn literal_boolean_value(
    &self,
    first: usize,
    test: usize,
    end: usize,
    grouped: Option<&Expr>,
  ) -> Option<(usize, Stmt)> {
    let (result, join) = literal_boolean_tail(&self.f.code, test)?;
    if join > end
      || result >= self.f.signature.stack as usize
      || self.has_external_entry(first, join)
    {
      return None;
    }
    let predicate = if let Some(grouped) = grouped {
      grouped.clone()
    } else {
      match self.ins(test)? {
        (Op::Test, input, 0, sense @ 0..=1, _) if input < self.f.signature.stack as usize => {
          let input = retain_local_operand(input, result);
          if sense == 0 {
            input
          } else {
            negate(input)
          }
        }
        (Op::Eq | Op::Lt | Op::Le, ..) => self.predicate_with_base(test, result)?,
        _ => return None,
      }
    };
    let value = if self.optimization == OptimizationLevel::Roundtrip {
      binary(
        "or",
        binary("and", predicate, Expr::Bool(true)),
        Expr::Bool(false),
      )
    } else {
      boolean(predicate)
    };
    Some((join, Stmt::assign(vec![Expr::Reg(result)], vec![value])))
  }

  fn boolean_with_local_fallback(
    &self,
    first: usize,
    fall: usize,
    jump: usize,
    end: usize,
    cond: &Expr,
  ) -> Option<(usize, Stmt)> {
    let join = fall + 3;
    if join > end || !(fall + 1..=fall + 2).contains(&jump) {
      return None;
    }
    let (Op::LoadBool, reg, 0, 1, _) = self.ins(fall + 1)? else {
      return None;
    };
    // An assignment such as `x = not test() or x` jumps over both boolean
    // loads when it keeps x. The other edge selects one load in the pair.
    if reg >= usize::from(self.f.signature.stack)
      || !matches!(self.ins(fall + 2), Some((Op::LoadBool, dst, 1, 0, _)) if dst == reg)
      || self.ins(fall)?.0 != Op::Jmp
      || self.target(fall)? != join
      || self.has_external_entry(first, join)
    {
      return None;
    }
    let cond = if first + 2 == fall {
      self.predicate_with_base(first, reg)?
    } else {
      cond.clone()
    };
    let (operator, tested) = if jump == fall + 2 {
      ("or", invert_guard(cond))
    } else {
      ("and", cond)
    };
    let value = binary(operator, boolean(tested), Expr::RetainedLocal(reg));
    Some((join, Stmt::assign(vec![Expr::Reg(reg)], vec![value])))
  }

  pub(super) fn literal_true_with_local_fallback(
    &self,
    test: usize,
    end: usize,
  ) -> Option<(usize, Stmt)> {
    let join = test + 6;
    if self.optimization != OptimizationLevel::Roundtrip
      || join > end
      || !matches!(self.graph.lift(test).ok()?.operation, Operation::Test(_))
      || self.plain_jump_target(test + 1) != Some(join)
      || self.plain_jump_target(test + 2) != Some(join - 1)
      || self.plain_jump_target(test + 3) != Some(join)
      || self.has_external_entry(test, join)
    {
      return None;
    }
    // In `x = condition and true or x`, the fallback can keep x without
    // emitting a MOVE. The earlier compiler leaves both literal jumps.
    let result = self.graph.lift(join - 2).ok()?.boolean_load(false, true)?;
    if result >= usize::from(self.f.signature.stack)
      || self.graph.lift(join - 1).ok()?.boolean_load(true, false) != Some(result)
    {
      return None;
    }
    let predicate = self.predicate_with_base(test, result + 1)?;
    let value = binary(
      "or",
      binary("and", predicate, Expr::Bool(true)),
      Expr::RetainedLocal(result),
    );
    Some((join, Stmt::assign(vec![Expr::Reg(result)], vec![value])))
  }

  // Both the guard's skip and TESTSET's rejected edge keep the old value.
  // Lua can omit the fallback MOVE when the expression assigns to itself.
  pub(super) fn guarded_update(
    &mut self,
    first: usize,
    test: usize,
    join: usize,
    depth: usize,
    guard: &Expr,
  ) -> Option<Stmt> {
    if join < test + 4 || join - test > 36 || self.target(test + 1)? != join {
      return None;
    }
    let test_set = self.test_set_for_lift(join - 2)?;
    let (dst, src) = (test_set.copy.destination, test_set.copy.source);
    let jump_on_true = test_set.jump_on_truthy()?;
    let registers = usize::from(self.f.signature.stack);
    if dst >= registers
      || src >= registers
      || self.ins(join - 1)?.0 != Op::Jmp
      || self.target(join - 1)? != join
      || self.has_external_entry(first, join)
      || !self.choice_value_setup(test + 2, join - 2, src)
    {
      return None;
    }
    let (value, written) = self.inline_operand(test + 2, join - 2, Expr::Reg(src), depth)?;
    if written & (slot(dst) | self.captured_at(test)) != Registers::EMPTY
      || !self.dead_from(vec![(join, written)])
    {
      return None;
    }
    let fallback = Expr::RetainedLocal(dst);
    let expression = if jump_on_true {
      binary("or", binary("and", guard.clone(), value), fallback)
    } else {
      binary(
        "and",
        binary("or", invert_guard(guard.clone()), value),
        fallback,
      )
    };
    Some(Stmt::assign(vec![Expr::Reg(dst)], vec![expression]))
  }

  // An inline table may be populated by SETTABLE or SETLIST before the
  // test. Only include writes to a table created inside this operand.
  fn choice_value_setup(&self, start: usize, end: usize, result: usize) -> bool {
    let mut tables = Registers::EMPTY;
    self.graph.lift_block(start..end).all(|step| {
      let Ok(step) = step else { return false };
      match step.operation {
        // The closure and its capture descriptors form one operand.
        Operation::Closure { target, .. }
          if target == result && step.pc == start && step.end == end =>
        {
          true
        }
        Operation::NewTable { target, .. } if target >= result => {
          tables |= slot(target);
          true
        }
        Operation::Store(Store::Field { table, .. }) => tables.contains(table),
        Operation::List(batch) => tables.contains(batch.table),
        _ => step.value_destination().is_some_and(|r| {
          let valid = !tables.contains(result) || r > result;
          tables &= !slot(r);
          valid
        }),
      }
    })
  }

  pub(super) fn choice_arm(&self, start: usize, join: usize) -> PlanChoiceArm<'_> {
    PlanChoiceArm {
      constants: self.f.constant_pool(),
      captured: self.captured_at(start),
      parameters: Registers::below(self.f.signature.parameters as usize),
      live: self.live_at(join),
      optimization: self.optimization,
    }
  }

  // In "guard and value or default", the failed guard jumps straight
  // to the default. The value's own test jumps past it, carrying the
  // selected value in the result register. The dual form ends in "and".
  pub(super) fn guarded_value(
    &mut self,
    pc: usize,
    default: usize,
    end: usize,
    depth: usize,
    loop_exit: Option<usize>,
    guard: &Expr,
  ) -> Option<BranchStep> {
    if default < pc + 4 || default >= end || self.target(pc + 1)? != default {
      return None;
    }
    if self.ins(default - 1)?.0 != Op::Jmp {
      return None;
    }
    let test_pc = default - 2;
    let (dst, tested, jump_on_true) = match self.ins(test_pc)? {
      (Op::TestSet, ..) => {
        let test = self.test_set_for_lift(test_pc)?;
        (
          test.copy.destination,
          test.copy.source,
          test.jump_on_truthy()?,
        )
      }
      (Op::Test, operand, _, sense, _) => (operand, operand, sense != 0),
      _ => return None,
    };
    let join = self.target(default - 1)?;
    let registers = self.f.signature.stack as usize;
    if join <= default
      || join > end
      || dst >= registers
      || tested >= registers
      || self.crosses_loop_header(pc, default)
    {
      return None;
    }
    // Restrict the candidate to a straight-line calculation of one value.
    // The default can be another choice, a table constructor or a call.
    if default - pc > 36 || !self.choice_value_setup(pc + 2, default - 2, tested) {
      return None;
    }
    let (value, written) = self.inline_operand(pc + 2, default - 2, Expr::Reg(tested), depth)?;
    // TESTSET copies the selected value only on the jump to the join.
    // A fallback such as "a and b or c and d or x" can still read the
    // previous x if none of the setup writes reached its slot.
    let keeps_dst = self.live_at(default).contains(dst);
    if (keeps_dst && tested == dst)
      || (written | slot(dst)) & self.captured_at(pc) != Registers::EMPTY
      || !self.dead_from(vec![(default, written), (join, written & !slot(dst))])
    {
      return None;
    }
    let fallback = self.region(default, join, depth + 1, loop_exit)?;
    let (selected, use_default) = if jump_on_true {
      (binary("and", guard.clone(), value), negate(Expr::Reg(dst)))
    } else {
      (
        binary("or", invert_guard(guard.clone()), value),
        Expr::Reg(dst),
      )
    };
    // Keep the whole selection in one assignment when both tests use
    // this fallback. Writing the intermediate result can add a TESTSET.
    if let Some((dest, right)) = self.choice_arm(default, join).plan(fallback.as_slice()) {
      if dest == dst {
        let op = if jump_on_true { "or" } else { "and" };
        return Some(BranchStep::value(
          join,
          Stmt::assign(vec![Expr::Reg(dst)], vec![binary(op, selected, right)]),
        ));
      }
    }
    // Splitting the expression would overwrite the old value too early.
    if keeps_dst {
      return None;
    }
    Some(BranchStep::pair(
      join,
      [
        Stmt::assign(vec![Expr::Reg(dst)], vec![selected]),
        Stmt::If(self.condition(test_pc, use_default), fallback, Vec::new()),
      ],
    ))
  }
}

#[cfg(test)]
mod tests {
  use super::{binary, shared_choice, Expr::*};

  #[test]
  fn shared_comparisons_keep_the_binding_required_by_either_path() {
    let compare = |slot| binary("==", slot, Bool(false));
    let prefix = binary("and", Reg(0), Reg(1));
    let result = binary("or", prefix, compare(RetainedLocal(2)));
    for (long, short) in [(RetainedLocal(2), Reg(2)), (Reg(2), RetainedLocal(2))] {
      let extended = binary("or", Reg(1), compare(long));
      assert_eq!(
        shared_choice(&Reg(0), &extended, &compare(short), true).as_ref(),
        Some(&result)
      );
    }
  }

  #[test]
  fn choices_can_rejoin_before_the_shared_value_and_fallback() {
    for (outer, inner, positive) in [("or", "and", false), ("and", "or", true)] {
      let extended = binary(outer, binary(inner, Reg(1), RetainedLocal(2)), Reg(3));
      let shared = binary(outer, Reg(2), RetainedLocal(3));
      let gate = binary(outer, Reg(0), Reg(1));
      let expected = binary(
        outer,
        binary(inner, gate, RetainedLocal(2)),
        RetainedLocal(3),
      );
      assert_eq!(
        shared_choice(&Reg(0), &extended, &shared, positive),
        Some(expected)
      );
      for different in [binary(outer, Reg(4), Reg(3)), binary(outer, Reg(2), Reg(4))] {
        assert!(shared_choice(&Reg(0), &extended, &different, positive).is_none());
      }
    }
  }

  #[test]
  fn changed_comparisons_do_not_share_a_fallback() {
    let extended = binary("or", Reg(1), binary("==", RetainedLocal(2), Bool(false)));
    for other in [
      binary("==", Reg(3), Bool(false)),
      binary("~=", Reg(2), Bool(false)),
      binary("==", Reg(2), Bool(true)),
    ] {
      assert!(shared_choice(&Reg(0), &extended, &other, true).is_none());
    }
  }
}
