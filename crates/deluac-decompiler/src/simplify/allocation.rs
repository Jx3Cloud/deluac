//! Read compiler allocation evidence from the structured IR.
use crate::bytecode::Operand;
use crate::ir::{Condition, Expr, ReturnSite, Stmt, UnaryOp};
use crate::registers::{slot as bit, Registers as Live};
use Expr::*;

// A field tested immediately before a return uses a temporary. A
// return in that arm identifies where allocation started for the test.
pub(crate) fn guarded_return_base(statement: &Stmt) -> Option<usize> {
  let Stmt::If(test, yes, no) = statement else {
    return None;
  };
  if !matches!(test.expr, Field(..)) {
    return None;
  };
  let ([ret @ Stmt::Return { .. }], []) = (yes.as_slice(), no.as_slice()) else {
    return None;
  };
  let base = operand_frame_base(ret)?;
  (test.reads() & !Live::below(base) == Live::EMPTY).then_some(base)
}

pub(crate) fn operand_frame_base(statement: &Stmt) -> Option<usize> {
  match statement {
    Stmt::If(test, ..) => test.temporary_base(),
    // A repeat test runs after the body, with its locals still live.
    Stmt::While(setup, test, ..) if setup.is_empty() => test.temporary_base(),
    Stmt::ElseIf(arms, _) => arms.first()?.0.temporary_base(),
    Stmt::Call { base, .. } => Some(*base),
    Stmt::For(.., frame) | Stmt::Each(.., frame) => Some(frame.base),
    Stmt::Return {
      site: Some(ReturnSite { base, .. }),
      values,
    } if !values.is_empty() && !super::reads(values).contains(*base) => Some(*base),
    Stmt::Set(targets, values) => targets.temporary_base(values).or(match values.as_slice() {
      [value] => value.frame_base(),
      _ => None,
    }),
    _ => None,
  }
}

// Any allocation inside a loop puts an upper bound on the number of
// enclosing locals. It need not be the loop's first allocation. In
// particular, until can run above locals declared earlier in the body.
// Use this only to end a dead binding, never to count new declarations.
pub(crate) fn loop_local_limit(statement: &Stmt) -> Option<usize> {
  let (head, body, scope, test) = match statement {
    Stmt::While(setup, test, body, scope) => (setup.as_slice(), body, scope, test),
    Stmt::Repeat(body, test, scope, _) => (&[][..], body, scope, test),
    _ => return None,
  };
  let close = scope.as_ref().map(|scope| scope.first_local);
  head
    .iter()
    .chain(body)
    .filter_map(local_limit)
    .chain(test.temporary_base())
    .chain(close)
    .min()
}

pub(crate) fn local_limit(statement: &Stmt) -> Option<usize> {
  match statement {
    Stmt::If(test, yes, no) => yes
      .iter()
      .chain(no)
      .filter_map(local_limit)
      .chain(test.temporary_base())
      .min(),
    Stmt::ElseIf(arms, tail) => arms
      .iter()
      .flat_map(|(test, arm)| {
        test
          .temporary_base()
          .into_iter()
          .chain(arm.iter().filter_map(local_limit))
      })
      .chain(tail.iter().filter_map(local_limit))
      .min(),
    Stmt::Locals(slots, _, _) => slots.iter().next(),
    Stmt::While(..) | Stmt::Repeat(..) => loop_local_limit(statement),
    _ => operand_frame_base(statement),
  }
}

// The first allocation in an arm can also identify the frame used
// to test a local. Ignore arms without evidence, and reject conflicting
// bases. Scope recovery may already have wrapped the first statement.
pub(crate) fn first_arm_frame(yes: &[Stmt], no: &[Stmt]) -> Option<usize> {
  common_arm_frame(yes, no, false)
}

// A guard and the first allocation inside its arms bound the lifetime
// of earlier locals. Keep this evidence before an elseif chain forms
// or the arms give up their common continuation.
pub(crate) fn branch_frame(statement: &Stmt) -> Option<usize> {
  let (test, yes, no) = match statement {
    Stmt::If(test, yes, no) => (test, yes, no.as_slice()),
    Stmt::ElseIf(arms, _) => {
      let (test, arm) = arms.first()?;
      (test, arm, &[][..])
    }
    _ => return None,
  };
  test
    .temporary_base()
    .or_else(|| direct_guard_frame(test, yes, no))
}

// Only a direct test can use the frame of its arms. An unsupported
// condition and a condition with conflicting allocations are inconclusive.
pub(crate) fn direct_guard_frame(test: &Condition, yes: &[Stmt], no: &[Stmt]) -> Option<usize> {
  if !test.can_use_arm_frame() {
    return None;
  }
  // A bare return with a known local extent fixes the first free slot
  // even when the guard allocates no operand registers of its own.
  let base = match (yes, no) {
    (
      [Stmt::Return {
        site: Some(site),
        values,
      }],
      [],
    ) if values.is_empty() && site.reserved != Live::EMPTY => site.base,
    _ => first_arm_frame(yes, no)?,
  };
  (test.reads() & !Live::below(base) == Live::EMPTY).then_some(base)
}

// Only infer fresh locals when the test itself needs no temporary.
// A field lookup in the guard could otherwise occupy the candidate slot.
pub(crate) fn branch_local_frame(test: &Condition, yes: &[Stmt], no: &[Stmt]) -> Option<usize> {
  let base = common_arm_frame(yes, no, true)?;
  (test.can_use_arm_frame() && test.reads() & !Live::below(base) == Live::EMPTY).then_some(base)
}

// A returning arm can declare the control variables of a while loop in
// the slots of a preceding block. The return frame fixes their upper
// bound, and the first test must consume the freshly written values.
fn while_local_frame(arm: &[Stmt]) -> Option<usize> {
  let [first, .., ret @ Stmt::Return { .. }] = arm else {
    return None;
  };
  let top = operand_frame_base(ret)?;
  let start = first.local_initializer()?.iter().next()?;
  let count = top.checked_sub(start)?;
  let (initializers, rest) = arm.split_at_checked(count)?;
  let [Stmt::While(setup, test, ..), ..] = rest else {
    return None;
  };
  let tested = test.reads();
  (count > 0
    && setup.is_empty()
    && initializers
      .iter()
      .zip(start..top)
      .all(|(stmt, slot)| stmt.local_initializer() == Some(bit(slot)) && tested.contains(slot))
    && super::before(arm, Live::EMPTY, Live::ALL) & !Live::below(start) == Live::EMPTY)
    .then_some(start)
}

// A return can reveal the new binding even when its initializer is
// never read. Otherwise require both a use before the next write and
// an allocation immediately above the binding. A computed expression
// also needs evidence of the slot's release inside this arm.
fn arm_initializer_frame(
  dst: usize,
  value: &Expr,
  tail: &[Stmt],
  infer_locals: bool,
) -> Option<usize> {
  if value.reads() & !Live::below(dst) != Live::EMPTY {
    return None;
  }
  let next = match tail.first()? {
    Stmt::If(_, yes, no) => first_arm_frame(yes, no),
    stmt => operand_frame_base(stmt),
  };
  if next != Some(dst + 1) {
    return None;
  }
  let literal = matches!(value, K(_) | Nil | Bool(_));
  if matches!(tail, [Stmt::Return { .. }])
    && (literal || matches!(value, Reg(_) | RetainedLocal(_)))
  {
    return Some(dst);
  }
  (infer_locals
    && (literal
      || tail
        .iter()
        .any(|stmt| operand_frame_base(stmt) == Some(dst)))
    && super::before(tail, Live::EMPTY, Live::EMPTY).contains(dst))
  .then_some(dst)
}

fn common_arm_frame(yes: &[Stmt], no: &[Stmt], infer_locals: bool) -> Option<usize> {
  let mut arms = [yes, no].into_iter().filter_map(|mut arm| {
    let mut scoped = Live::EMPTY;
    while let [Stmt::Locals(bindings, body, end), rest @ ..] = arm {
      scoped |= *bindings;
      // Scope recovery can have already removed the final allocation
      // from the arm's inner block. It still fixes the lifetime of the
      // binding introduced at the start of that block. A known slot
      // reuse already supplies this evidence, even if the next
      // allocation is in the continuation outside the arm.
      if let Some(base) = bindings.iter().next() {
        if body.first().and_then(Stmt::local_initializer) == Some(*bindings)
          && (*end == crate::ir::LocalScopeEnd::BeforeReuse
            || rest.first().and_then(operand_frame_base) == Some(base))
        {
          return Some(base);
        }
      }
      arm = body;
    }
    if infer_locals {
      if let Some(base) = while_local_frame(arm) {
        return Some(base);
      }
    }
    let (first, tail) = arm.split_first()?;
    if let Stmt::If(guard, yes, no) = first {
      // A constant guard allocates no operands. Its skipped arm is
      // still compiled and can reveal the original declaration frame.
      return guard.temporary_base().or_else(|| {
        if infer_locals && matches!(guard.expr, Bool(_)) {
          branch_local_frame(guard, yes, no)
        } else {
          direct_guard_frame(guard, yes, no)
        }
      });
    }
    if let Stmt::Set(to, values) = first {
      if let ([Reg(dst)], [value]) = (to.as_slice(), values.as_slice()) {
        match value {
          Binary("..", _, _, base) => return *base,
          Binary(_, left, _, _) if infer_locals => {
            if let Call(.., base) | Method(.., base) = left.as_ref() {
              return Some(*base);
            }
          }
          _ => {}
        }
        if let Some(base) =
          arm_initializer_frame(*dst, value, tail, infer_locals || scoped.contains(*dst))
        {
          return Some(base);
        }
      }
    }
    operand_frame_base(first).or_else(|| loop_local_limit(first))
  });
  arms.next().filter(|&base| arms.all(|r| r == base))
}

// NEWTABLE always allocates before evaluating the fields. A value
// in the preceding slot was already a local when its constructor ran.
pub(super) fn constructor_reads_local(stmt: &Stmt, slot: usize) -> bool {
  matches!(stmt, Stmt::Set(_, values) | Stmt::Return { values, .. }
    if matches!(values.as_slice(), [table @ Table { base, .. }]
      if *base == slot + 1 && table.reads().contains(slot)))
}

pub(super) fn lower_rk(operand: &Expr, limit: usize, cells: Live) -> bool {
  match operand.as_rk() {
    Some(Operand::Register(r)) => r < limit && !cells.contains(r),
    Some(Operand::Constant(_)) => true,
    None => false,
  }
}

fn lower_test(condition: &Expr, limit: usize, cells: Live) -> bool {
  let rk = |operand: &Expr| lower_rk(operand, limit, cells);
  rk(condition)
    || matches!(condition, Binary("==" | "~=" | "<" | "<=" | ">" | ">=", a, b, _)
      if rk(a) && rk(b))
}

pub(super) fn uses_only_lower_registers(stmt: &Stmt, limit: usize, cells: Live) -> bool {
  let local = |register| register < limit && !cells.contains(register);
  let rk = |operand: &Expr| lower_rk(operand, limit, cells);
  match stmt {
    Stmt::Set(targets, values) => match (targets.as_slice(), values.as_slice()) {
      ([Reg(r)], [value]) if local(*r) => {
        rk(value)
          || matches!(value, Bool(_) | Nil)
          || matches!(value, Field(table, key)
            if matches!(table.as_ref(), Reg(r) | RetainedLocal(r) if local(*r)) && rk(key))
          || value
            .arithmetic_operands()
            .is_some_and(|(a, b)| rk(a) && rk(b))
      }
      ([Field(table, key)], [value]) => {
        matches!(table.as_ref(), Reg(r) | RetainedLocal(r) if local(*r)) && rk(key) && rk(value)
      }
      _ => false,
    },
    Stmt::If(condition, yes, no) => {
      lower_test(condition, limit, cells)
        && yes
          .iter()
          .chain(no)
          .all(|stmt| uses_only_lower_registers(stmt, limit, cells))
    }
    Stmt::Empty => true,
    _ => false,
  }
}

// A simple condition can share the frame of its first allocating branch.
pub(super) fn branch_allocates_at(body: &[Stmt], base: usize, cells: Live) -> bool {
  let Some(first) = body
    .iter()
    .find(|stmt| !uses_only_lower_registers(stmt, base, cells))
  else {
    return false;
  };
  match first {
    Stmt::Call { base: call, .. } => *call == base,
    Stmt::Set(to, from) => matches!((to.first(), from.as_slice()),
      (Some(Reg(dst)), [Call(_, _, call) | Method(_, _, _, call)]) if *dst == base && *call == base),
    Stmt::If(test, ..) if test.temporary_base() == Some(base) => true,
    Stmt::If(test, yes, no) if lower_test(test, base, cells) => {
      branch_allocates_at(yes, base, cells) || branch_allocates_at(no, base, cells)
    }
    _ => false,
  }
}

pub(crate) fn first_choice_operand(mut expression: &Expr) -> &Expr {
  while let Binary("and" | "or", first, _, _) = expression {
    expression = first;
  }
  expression
}

pub(super) fn first_test(expression: &Expr) -> &Expr {
  let mut operand = first_choice_operand(expression);
  while let Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) = operand {
    operand = first_choice_operand(inner);
  }
  operand
}

// Check direct uses throughout a short circuit. A comparison or a
// computed operand can use its input slot for a different purpose.
pub(super) fn direct_choice_read(expr: &Expr, slot: usize) -> bool {
  match expr {
    Binary("and" | "or", left, right, _) => {
      direct_choice_read(left, slot) || direct_choice_read(right, slot)
    }
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, operand) => direct_choice_read(operand, slot),
    _ => matches!(expr, Reg(r) | RetainedLocal(r) if *r == slot),
  }
}

// Look for the register in the first test of the choice. A register used
// inside an operand's computation does not get its own slot for the test.
pub(super) fn choice_tests_register(expression: &Expr, register: usize) -> bool {
  let reads_register =
    |operand: &Expr| matches!(operand, Reg(r) | RetainedLocal(r) if *r == register);
  match first_test(expression) {
    Binary("==" | "~=" | "<" | "<=" | ">" | ">=", left, right, _) => {
      reads_register(left) || reads_register(right)
    }
    operand => reads_register(operand),
  }
}

pub(super) fn guard_call_at(test: &Expr, slot: usize) -> bool {
  guard_call_base(test) == Some(slot)
}

pub(super) fn guard_call_base(test: &Expr) -> Option<usize> {
  let call = |value: &Expr| match value {
    Call(.., base) | Method(.., base) => Some(*base),
    _ => None,
  };
  match test {
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, test) => guard_call_base(test),
    Binary("==" | "~=" | "<" | "<=" | ">" | ">=", left, right, _) => call(left)
      .filter(|&base| lower_rk(right, base, Live::EMPTY))
      .or_else(|| call(right).filter(|&base| lower_rk(left, base, Live::EMPTY))),
    _ => call(test),
  }
}

// A call tested on its own or against an RK constant starts above the
// enclosing locals. Its result may still be in a separate register write.
pub(super) fn locals_below_test_call(test: &Expr, preceding: Option<&Stmt>) -> Live {
  let is_rk_constant = |expr: &Expr| matches!(expr.as_rk(), Some(Operand::Constant(_)));
  // The first test starts with no short-circuit temporaries reserved.
  let operand = match first_test(test) {
    Binary("==" | "~=" | "<" | "<=" | ">" | ">=", left, right, _) if is_rk_constant(left) => {
      right.as_ref()
    }
    Binary("==" | "~=" | "<" | "<=" | ">" | ">=", left, right, _) if is_rk_constant(right) => {
      left.as_ref()
    }
    operand => operand,
  };
  match (operand, preceding) {
    (Call(_, _, base) | Method(_, _, _, base), _) => Live::below(*base),
    (Reg(result), Some(Stmt::Set(to, from)))
      if matches!((to.as_slice(), from.as_slice()),
        ([Reg(dst)], [Call(_, _, base) | Method(_, _, _, base)]) if dst == result && base == result) =>
    {
      Live::below(*result)
    }
    _ => Live::EMPTY,
  }
}

pub(super) fn branch_updates_outer_local_before_call_results(arm: &[Stmt], guard: usize) -> bool {
  let [update @ Stmt::Set(target, value), Stmt::Set(results, call), ..] = arm else {
    return false;
  };
  matches!((target.as_slice(), value.as_slice()), ([Reg(outer)], [Call(..) | Method(..)])
    if *outer < guard)
    && !update.free_registers().contains(guard)
    && matches!(call.as_slice(), [Call(..) | Method(..)])
    && results.len() > 1
    && results
      .iter()
      .enumerate()
      .all(|(offset, target)| matches!(target, Reg(result) if *result == guard + 1 + offset))
}

// An outer-local update can leave the comparison operand reserved below
// the temporaries for a second test in the loop body.
pub(super) fn loop_branch_reserves_guard(
  arm: &[Stmt],
  guard: usize,
  outer: Live,
  cells: Live,
) -> bool {
  let [update @ Stmt::Set(targets, _), setup @ .., Stmt::Set(result, call), Stmt::If(test, ..)] =
    arm
  else {
    return false;
  };
  matches!(targets.as_slice(), [Reg(slot)] if outer.contains(*slot))
    && uses_only_lower_registers(update, guard, cells)
    && setup.iter().all(|stmt| {
      matches!(stmt, Stmt::Set(to, _)
      if matches!(to.as_slice(), [Reg(slot)] if *slot > guard))
    })
    && matches!((result.as_slice(), call.as_slice()),
      ([Reg(slot)], [Call(..) | Method(..)]) if *slot == guard + 1)
    && choice_tests_register(test, guard + 1)
}

// Method preparation can still contain the receiver copy before SELF
// is folded. The call may already be the left operand of a calculation.
fn staged_method(value: &Expr, receiver: usize) -> bool {
  let first = match value {
    Binary(_, left, ..) => left.as_ref(),
    _ => value,
  };
  matches!(first, Call(callee, args, base)
    if *base + 1 == receiver
      && matches!(callee.as_ref(), Field(table, _) if matches!(table.as_ref(), Reg(saved) if *saved == receiver))
      && matches!(args.first(), Some(Reg(saved)) if *saved == receiver))
}

// SELF saves a receiver and looks up a method in a single instruction.
// When the backward sweep has folded just the lookup, its call already
// determines the frame. Do not count the pending copy as a new local.
pub(super) fn following_evaluation(later: &[(Stmt, Live)]) -> Option<&Stmt> {
  let ((first, _), rest) = later.split_last()?;
  if let (Stmt::Set(to, _), Some((next, _))) = (first, rest.last()) {
    let call = match next {
      Stmt::Call { expression, .. } => Some(expression),
      Stmt::Set(_, values) | Stmt::Return { values, .. } => match values.as_slice() {
        [Spread(call) | SingleResult(call)] => Some(call.as_ref()),
        [call] => Some(call),
        _ => None,
      },
      _ => None,
    };
    if matches!((to.as_slice(), call), ([Reg(r)], Some(call)) if staged_method(call, *r)) {
      return Some(next);
    }
  }
  Some(first)
}

pub(super) fn following_call_at(following: &[(Stmt, Live)], slot: usize) -> bool {
  match following {
    [.., (Stmt::Set(to, from), _), (Stmt::Set(copy, _), _)]
      if matches!((to.as_slice(), from.as_slice(), copy.as_slice()),
        ([Reg(base)], [value], [Reg(receiver)])
          if *base == slot && *receiver == slot + 1 && staged_method(value, *receiver)) =>
    {
      true
    }
    [.., (Stmt::Set(to, from), _)] => {
      // A recovered assignment can expose the same allocation through
      // its call, after the result slots have disappeared from the IR.
      if let [Spread(call) | SingleResult(call)] = from.as_slice() {
        let locals = to.iter().fold(Live::EMPTY, |locals, target| match target {
          RetainedLocal(dst) => locals | bit(*dst),
          _ => locals,
        });
        let local = |expr: &Expr| matches!(expr, Reg(r) | RetainedLocal(r) if *r < slot && !locals.contains(*r));
        if matches!(call.as_ref(), Call(_, _, base) | Method(_, _, _, base) if *base == slot)
          && to.iter().all(|target| match target {
            Field(table, key) => {
              local(table) && (local(key) || matches!(key.as_ref(), K(k) if *k < 256))
            }
            RetainedLocal(dst) => *dst < slot,
            Up(_) | Global(_) => true,
            _ => false,
          })
        {
          return true;
        }
      }
      matches!(from.as_slice(), [Call(..) | Method(..)])
        && !to.is_empty()
        && to
          .iter()
          .enumerate()
          .all(|(offset, target)| matches!(target, Reg(dst) if *dst == slot + offset))
    }
    [.., (Stmt::Call { base, .. }, _)] => *base == slot,
    _ => false,
  }
}

// A captured-table store can use the first temporary above a receiver
// local. An adjacent, simple notification guard exposes that call base.
pub(super) fn field_store_before_guarded_call(following: &[(Stmt, Live)], slot: usize) -> bool {
  let [.., (Stmt::If(test, yes, no), _), (Stmt::Set(to, from), _)] = following else {
    return false;
  };
  let is_lower = |expr: &Expr| lower_rk(expr, slot, Live::EMPTY);
  matches!((to.as_slice(), from.as_slice()), ([Field(table, key)], [value])
    if matches!(table.as_ref(), Up(_)) && is_lower(key) && is_lower(value))
    && matches!(&test.expr, Reg(r) | RetainedLocal(r) if *r < slot)
    && [(yes, no), (no, yes)].into_iter().any(|(arm, other)| {
      other.is_empty() && matches!(arm.as_slice(), [Stmt::Call { base, .. }] if *base == slot + 1)
    })
}

// A call with an open last argument may still have its argument setup
// between the callee lookup and the call in this simplification pass.
pub(super) fn following_open_call_at(following: &[(Stmt, Live)], slot: usize) -> bool {
  let mut statements = following.iter().rev();
  if !matches!(statements.next(), Some((Stmt::Set(to, from), _))
    if matches!((to.as_slice(), from.as_slice()), ([Reg(base)], [Global(_) | Up(_)]) if *base == slot))
  {
    return false;
  }
  for (stmt, _) in statements {
    match stmt {
      Stmt::Set(to, _) if matches!(to.as_slice(), [Reg(temp)] if *temp > slot) => continue,
      Stmt::Call {
        base,
        expression: Call(callee, args, _),
      } => {
        return *base == slot
          && matches!(&**callee, Reg(callee) if *callee == slot)
          && matches!(args.last(), Some(Spread(_)));
      }
      _ => break,
    }
  }
  false
}
