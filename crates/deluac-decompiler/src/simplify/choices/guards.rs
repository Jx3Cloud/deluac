//! Simplify control flow once all lexical scopes have been recovered.
use crate::ir::{Condition, Expr, LocalScopeEnd, Stmt, UnaryOp};
use crate::registers::Registers;
use crate::render::fits_expression;
use crate::simplify::predicates::Guard;

pub(super) fn direct(test: &Condition) -> bool {
  !test.has_terminal_break() && direct_operand(test)
}

pub(super) fn direct_operand(test: &Condition) -> bool {
  test.can_use_arm_frame()
    && !test.observed_result()
    && !test.retains_write()
    && !test.jump_literal()
    && test.explicit_skip().is_none()
}

pub(super) fn transfer(body: &[Stmt]) -> bool {
  Stmt::any_in(body, |stmt| {
    matches!(
      stmt,
      Stmt::Label(_)
        | Stmt::Locals(_, _, LocalScopeEnd::Label(_))
        | Stmt::Goto { .. }
        | Stmt::Close { .. }
    )
  })
}

// A known predicate can remove a NOT or a whole arm. Both can
// determine how much stack space a prior callback saw.
fn can_refine(test: &Condition, arm: &[Stmt], frame: Option<usize>) -> bool {
  !test.retains_negation() && !frame.is_some_and(|top| super::unused::reserves_top(arm, top))
}

// Follow only a straight-line path. A new binding hides the old
// local and assignment invalidates the fact before the next statement.
fn refine_path(mut guard: Guard<'_>, mut body: &mut [Stmt], options: super::ReadableChoices<'_>) {
  let frame = options.stack_limit();
  let reads = guard.reads();
  if frame.is_none() {
    guard.stable = reads & !options.observable;
  }
  while let Some((stmt, rest)) = body.split_first_mut() {
    body = rest;
    match stmt {
      Stmt::Locals(slots, inner, _) => {
        if reads & *slots != Registers::EMPTY {
          return;
        }
        body = inner;
        continue;
      }
      Stmt::If(next, yes, _) => {
        // When a known outcome makes this exit unconditional, its
        // continuation can disappear. Even an unreachable return
        // can reserve slots observed by an earlier lookup.
        if !body.is_empty()
          && options
            .choice_frame
            .and_then(|f| f.last_reservation)
            .is_some_and(|last| next.last_test().is_none_or(|pc| pc < last))
          && exits(yes)
        {
          return;
        }
        if can_refine(next, yes, frame) {
          guard.apply(&mut next.expr, true, frame);
        }
        return;
      }
      Stmt::ElseIf(arms, _) => {
        if let Some((next, arm)) = arms.first_mut() {
          if can_refine(next, arm, frame) {
            guard.apply(&mut next.expr, true, frame);
          }
        }
        return;
      }
      Stmt::Return { values, .. } => {
        for value in values {
          guard.apply(value, false, frame);
          let Some(next) = guard.after_effect() else {
            break;
          };
          guard = next;
        }
        return;
      }
      Stmt::Set(to, values) => {
        if matches!(to.as_slice(), [Expr::Reg(_) | Expr::Up(_)])
          && values.len() == 1
          && !to
            .range()
            .and_then(|span| options.evaluation.frames.get(span.start))
            .is_some_and(|frame| frame.observable_temporary())
        {
          guard.apply(&mut values[0], false, frame);
        }
        for target in to.iter() {
          if let Expr::Reg(r) | Expr::RetainedLocal(r) = target {
            guard.stable &= !crate::registers::slot(*r);
          }
        }
      }
      Stmt::Call { .. } | Stmt::List(..) => {}
      _ => return,
    }
    let Some(next) = guard.after_effect() else {
      return;
    };
    guard = next;
  }
}

pub(super) fn refine_tests(
  stmt: &mut Stmt,
  following: &mut [Stmt],
  options: super::ReadableChoices<'_>,
) {
  let constants = &options.function.constants;
  let frame = options.stack_limit();
  let refine = |test: &Condition, taken: bool, body: &mut [Stmt]| {
    // Keep writes that preserve tested operands. Even an unreachable
    // arm can set the frame size seen by callbacks on the other path.
    if test.retains_arms() || test.retains_frame() && super::outcome(test) == Some(!taken) {
      return;
    }
    refine_path(Guard::new(test, taken, constants), body, options)
  };
  let (last, tail, exits_all) = match stmt {
    // Every entry into the body follows this successful test, even
    // when the previous iteration wrote one of its inputs.
    Stmt::While(setup, test, body, None) if setup.is_empty() => {
      if frame.is_none() && !super::unused::has_label(body) {
        refine(test, true, body);
      }
      return;
    }
    Stmt::If(test, yes, no) => {
      refine(test, true, yes);
      (test, no, exits(yes))
    }
    Stmt::ElseIf(arms, tail) => {
      let Some(((first, yes), rest)) = arms.split_first_mut() else {
        return;
      };
      refine(first, true, yes);
      let mut all = exits(yes);
      let mut previous = first;
      for (test, body) in rest {
        if can_refine(test, body, frame) {
          Guard::new(previous, false, constants).apply(&mut test.expr, true, frame);
        }
        if matches!(test.expr, Expr::Bool(false) | Expr::Nil) {
          continue;
        }
        refine(test, true, body);
        all &= exits(body);
        previous = test;
      }
      (previous, tail, all)
    }
    _ => return,
  };
  // A failure guard leaves just one way to reach the next statement.
  if tail.is_empty() && exits_all {
    if frame.is_some_and(|top| {
      matches!(following, [Stmt::If(_, yes, _), rest @ ..]
        if exits(yes) && super::unused::reserves_top(rest, top))
    }) {
      return;
    }
    refine(last, false, following);
  } else {
    refine(last, false, tail);
  }
}

// The renderer can spell a lone conditional in an else arm as elseif.
// Give all those tests a shared view of the final fallback before
// deciding whether it can be lifted or folded into a return.
pub(super) fn collect_alternatives(stmt: &mut Stmt) {
  // A folded test can require a separate write or a skipped arm
  // that sets the stack size. Keep it in its own if until its
  // storage and effects have been resolved.
  let eligible = |stmt: &Stmt| match stmt {
    Stmt::If(test, ..) => {
      !test.jump_literal()
        && !super::unused::keeps_skipped_arm(test)
        && super::outcome(test).is_none()
    }
    Stmt::ElseIf(..) => true,
    _ => false,
  };
  let nested = |arm: &[Stmt]| matches!(arm, [next] if eligible(next));
  if !eligible(stmt)
    || !matches!(stmt, Stmt::If(_, _, tail) | Stmt::ElseIf(_, tail) if nested(tail))
  {
    return;
  }
  let mut current = std::mem::replace(stmt, Stmt::Empty);
  let mut arms = Vec::new();
  loop {
    let mut tail = match current {
      Stmt::If(test, arm, tail) => {
        arms.push((test, arm));
        tail
      }
      Stmt::ElseIf(chain, tail) => {
        arms.extend(chain);
        tail
      }
      _ => unreachable!(),
    };
    if !nested(&tail) {
      *stmt = Stmt::ElseIf(arms, tail);
      return;
    }
    current = tail.pop().unwrap();
  }
}

// An empty outer alternative and a single inner conditional have the
// same failure path. Neither introduces a binding before the second test.
pub(super) fn combine_tests(body: &mut Vec<Stmt>) {
  for stmt in &mut *body {
    if let Stmt::ElseIf(arms, tail) = stmt {
      // Sibling arms are mutually exclusive. Unlike consecutive
      // statements, even a nonterminal action can execute only once.
      arms.dedup_by(|(right, b), (left, a)| {
        if same_action(a, b) && merge_tests(left, right) {
          share_stores(a, b);
          true
        } else {
          false
        }
      });
      share_fallback(arms, tail);
      if arms.len() == 1 {
        let (test, arm) = arms.pop().unwrap();
        *stmt = Stmt::If(test, arm, std::mem::take(tail));
      }
    }
    let (test, yes) = match stmt {
      Stmt::If(test, yes, no) if no.is_empty() => (test, yes),
      Stmt::ElseIf(arms, tail) if tail.is_empty() => {
        let Some((test, yes)) = arms.last_mut() else {
          continue;
        };
        (test, yes)
      }
      _ => continue,
    };
    let [Stmt::If(inner, arm, rest)] = yes.as_mut_slice() else {
      continue;
    };
    if can_chain(test)
      && rest.is_empty()
      && !(arm.is_empty() && (inner.observed_result() || inner.retains_write()))
    {
      let mut combined = test.clone().and(inner.clone());
      // Removing a bare return at function end can join tests after
      // predicate simplification. Consecutive reads of one binding
      // agree. A second field lookup or call can have a new result.
      if !combined.observed_result() && !combined.retains_write() {
        if let Some(binding) = test.common_binding(inner) {
          combined.expr = binding;
        }
      }
      if fits_expression(&combined) {
        *test = combined;
        *yes = std::mem::take(arm);
      }
    }
  }

  // The second test is conditional on the first having failed. Merge
  // only identical exits, retaining the original list of return values.
  body.dedup_by(|later, earlier| {
    let (Stmt::If(left, a, no), Stmt::If(right, b, rest)) = (earlier, later) else {
      return false;
    };
    no.is_empty() && rest.is_empty() && same_exit(a, b) && merge_tests(left, right)
  });
}

// Keep a short guard from obscuring the main test.
pub(super) const MAX_JOINED_TERMS: usize = 3;

pub(super) fn terms(test: &Expr) -> usize {
  match test {
    Expr::Binary("and" | "or", left, right, _) => terms(left) + terms(right),
    Expr::Unary(UnaryOp::Not | UnaryOp::MaterializedNot, value) => terms(value),
    _ => 1,
  }
}

fn share_stores(action: &mut [Stmt], other: &[Stmt]) {
  for (kept, removed) in action.iter_mut().zip(other) {
    kept.share_store(removed);
  }
}

fn same_action(a: &[Stmt], b: &[Stmt]) -> bool {
  same_exit(a, b)
    || !a.is_empty()
      && a == b
      && a.iter().all(|s| match s {
        Stmt::Call { .. } => true,
        Stmt::Set(to, _) => !to.declares_globals && to.attributes.is_empty(),
        _ => false,
      })
}

// Do this before simplifying the inner actions independently. A
// conditional call argument, for example, can hide a common call.
pub(super) fn share_nested(stmt: &mut Stmt, options: super::ReadableChoices<'_>) {
  let (test, yes, no) = match stmt {
    Stmt::If(test, yes, no) => (test, yes, no),
    Stmt::ElseIf(arms, tail) => {
      let Some((test, yes)) = arms.last_mut() else {
        return;
      };
      (test, yes, tail)
    }
    _ => return,
  };
  if no.is_empty() {
    return;
  }
  let [Stmt::If(inner, arm, rest)] = yes.as_mut_slice() else {
    return;
  };
  if !can_share(test, inner)
    || super::outcome(inner).is_some()
    || super::outcome(test).is_some()
    || super::unused::protects_nested(inner, arm, rest, options)
  {
    return;
  }
  // A failed outer test bypasses the inner test and its effects.
  if !arm.is_empty() && same_action(rest, no) {
    let combined = test.clone().and(inner.clone());
    if fits_expression(&combined) {
      *test = combined;
      share_stores(no, rest);
      *yes = std::mem::take(arm);
    }
  } else if same_action(arm, no) {
    let combined = test.clone().map_expr(Expr::inverted_test).or(inner.clone());
    if fits_expression(&combined) {
      *test = combined;
      share_stores(arm, no);
      *no = std::mem::take(rest);
      *yes = std::mem::take(arm);
    }
  }
}

fn can_share(first: &Condition, second: &Condition) -> bool {
  can_join(first)
    && !first.retains_negation()
    && first.explicit_skip().is_none()
    && second.explicit_skip().is_none()
    && !first.jump_literal()
    && !super::unused::keeps_skipped_arm(first)
    && !super::unused::keeps_skipped_arm(second)
    && terms(first) + terms(second) <= MAX_JOINED_TERMS
}

// In "if a then X elseif b then Y else X end", only a failed
// first test can reach b. Keep both tests in that order and use
// a single fallback for the two paths to X.
fn share_fallback(arms: &mut Vec<(Condition, Vec<Stmt>)>, tail: &mut [Stmt]) {
  let [.., (first, action), (second, other)] = arms.as_mut_slice() else {
    return;
  };
  if !same_action(action, tail) || !can_share(first, second) {
    return;
  }
  let test = first
    .clone()
    .map_expr(Expr::inverted_test)
    .and(second.clone());
  if fits_expression(&test) {
    *first = test;
    share_stores(tail, action);
    *action = std::mem::take(other);
    arms.pop();
  }
}

fn same_exit(a: &[Stmt], b: &[Stmt]) -> bool {
  match (a, b) {
    // Empty returns do not allocate a result. For other returns
    // preserve the base where Lua evaluates operands and callbacks.
    ([Stmt::Return { values: left, .. }], [Stmt::Return { values: right, .. }]) => {
      left.is_empty() && right.is_empty() || a == b
    }
    ([Stmt::Break], [Stmt::Break]) => true,
    // JumpSite equality includes the closing and escaping upvalues.
    ([Stmt::Goto { .. }], [Stmt::Goto { .. }]) => a == b,
    _ => false,
  }
}

// When another test follows, Lua still evaluates a comparison's
// operands and the result of a lookup or call. A terminal literal or
// NOT instruction can become just a jump, losing a required write.
fn can_chain(test: &Condition) -> bool {
  if !test.retains_write() {
    return true;
  }
  let mut last = &test.expr;
  while let Expr::Binary("and" | "or", _, right, _) = last {
    last = right;
  }
  if let Expr::Unary(UnaryOp::Not, value) = last {
    last = value;
  }
  matches!(
    last,
    Expr::Binary("==" | "~=" | "<" | "<=" | ">" | ">=", ..)
      | Expr::Call(..)
      | Expr::Field(..)
      | Expr::Method(..)
  )
}

fn can_join(first: &Condition) -> bool {
  can_chain(first) && !(first.observed_result() && super::unused::outcome(first).is_some())
}

pub(super) fn merge_tests(left: &mut Condition, right: &Condition) -> bool {
  if !can_join(left) {
    return false;
  }
  let combined = left.clone().or(right.clone());
  if !fits_expression(&combined) {
    return false;
  }
  *left = combined;
  true
}

fn exits(arm: &[Stmt]) -> bool {
  arm.last().is_some_and(leaves_block)
}

// A break ends the current path only within its own loop. Do not
// propagate it through the loop statement or past a terminal label.
fn leaves_block(stmt: &Stmt) -> bool {
  match stmt {
    Stmt::Return { .. } | Stmt::Break => true,
    Stmt::If(_, yes, no) => exits(yes) && exits(no),
    Stmt::ElseIf(arms, tail) => exits(tail) && arms.iter().all(|(_, arm)| exits(arm)),
    Stmt::Locals(_, body, end) => !matches!(end, LocalScopeEnd::Label(_)) && exits(body),
    _ => false,
  }
}

// Lua allows another statement after a conditional even when all
// alternatives exit. A label in that suffix can still have predecessors.
// Return false if a skipped path still determines the frame size.
// Folding its return into a reachable arm can drop the same slots.
pub(super) fn trim_unreachable(body: &mut Vec<Stmt>, frame: Option<usize>) -> bool {
  if let Some(index) = body.iter().position(leaves_block) {
    let tail = &body[index + 1..];
    if frame.is_some_and(|top| super::unused::reserves_top(tail, top)) {
      return false;
    }
    if !super::unused::has_label(tail) {
      body.truncate(index + 1);
    }
  }
  // A discarded guard can leave its effects and the selected exit
  // in a synthetic scope. Only expose the exit once it is last in
  // the enclosing block and the preceding statements need no locals.
  if let Some(Stmt::Locals(Registers::EMPTY, arm, LocalScopeEnd::Explicit)) = body.last_mut() {
    if let [prefix @ .., Stmt::Return { .. } | Stmt::Break] = arm.as_slice() {
      if can_move(prefix, false) && !super::unused::has_label(prefix) {
        let inner = std::mem::take(arm);
        body.pop();
        body.extend(inner);
      }
    }
  }
  true
}

// No new declarations may reach a continuation. A terminal return can
// keep its straight-line setup, since those locals end at the same exit.
// Nested conditionals and loops retain their own scopes.
pub(super) fn can_move(arm: &[Stmt], at_end: bool) -> bool {
  can_move_into(arm, at_end, None)
}

// While lifting an alternative, a parameter, a tested local, or a
// slot read by the assignment itself must already have a binding.
// Use live-in to exclude a closure capturing its own destination.
pub(super) fn can_move_into(arm: &[Stmt], at_end: bool, bound: Option<Registers>) -> bool {
  let returning = at_end && matches!(arm.last(), Some(Stmt::Return { .. }));
  arm.iter().all(|stmt| match stmt {
    Stmt::Call { .. }
    | Stmt::If(..)
    | Stmt::ElseIf(..)
    | Stmt::For(..)
    | Stmt::Each(..)
    | Stmt::While(..)
    | Stmt::Repeat(..) => true,
    Stmt::Set(to, _) => {
      let visible = bound.map_or(Registers::EMPTY, |outer| {
        outer | super::super::live_in(stmt, Registers::EMPTY, Registers::EMPTY)
      });
      to.attributes.is_empty()
        && !to.declares_globals
        && (returning
          || to.iter().all(|t| match t {
            Expr::Field(..) | Expr::Up(_) | Expr::Global(_) => true,
            Expr::Reg(r) | Expr::RetainedLocal(r) => visible.contains(*r),
            _ => false,
          }))
    }
    Stmt::Return { .. } | Stmt::Break => at_end,
    _ => false,
  })
}

// The next statement consumes this slot on either path. A local private
// to one arm would have to stay inside its original scope.
fn supplies_next(action: &[Stmt], next: Option<&Stmt>) -> bool {
  let ([Stmt::Set(to, values)], Some(next)) = (action, next) else {
    return false;
  };
  let ([Expr::Reg(slot)], [value]) = (to.as_slice(), values.as_slice()) else {
    return false;
  };
  to.attributes.is_empty()
    && !to.declares_globals
    && value.inert()
    && super::super::live_in(next, Registers::EMPTY, Registers::EMPTY).contains(*slot)
}

// An arm's last inferred scope can share the enclosing block's close.
// Keep labels inside their original branch, and don't lengthen a local's
// lifetime if a live continuation could follow it.
fn can_lift(arm: &[Stmt], at_end: bool, next: Option<&Stmt>, bound: Registers) -> bool {
  if let [prefix @ .., Stmt::Locals(_, inner, LocalScopeEnd::Inferred | LocalScopeEnd::Shared)] =
    arm
  {
    return at_end
      && (exits(inner) || matches!(next, Some(Stmt::Return { values, .. }) if values.is_empty()))
      && !super::unused::has_label(arm)
      && can_move_into(prefix, false, Some(bound));
  }
  can_move_into(arm, at_end, Some(bound))
}

// Keep the order of function definitions and global lookups when
// extracting a scoped alternative. A simple exit can lead either arm.
fn simple_exit(arm: &[Stmt]) -> bool {
  match arm {
    [Stmt::Break] => true,
    [Stmt::Return { values, .. }] => values.iter().all(|v| {
      matches!(
        v,
        Expr::Nil | Expr::K(_) | Expr::Bool(_) | Expr::Reg(_) | Expr::RetainedLocal(_)
      )
    }),
    _ => false,
  }
}

// Hoisting a fallback lookup before the first closure can change
// the enclosing function's upvalue order. A returned closure of
// its own can still serve as a short guard.
fn moves_lookup_before_closure(body: &[Stmt], exit: &[Stmt]) -> bool {
  matches!(exit, [Stmt::Return { values, .. }] if values.iter().any(|v| {
    matches!(v, Expr::Field(..) | Expr::Global(_) | Expr::Up(_) | Expr::TableUpvalue(_))
  }))
    && Stmt::any_in(
      body,
      |s| matches!(s, Stmt::Return { values, .. } if values.iter().any(|v| matches!(v, Expr::Closure { .. }))),
    )
}

fn take_continuation(
  stmt: &mut Stmt,
  at_end: bool,
  next: Option<&Stmt>,
  bound: Registers,
) -> Option<Vec<Stmt>> {
  if let Stmt::ElseIf(arms, tail) = stmt {
    // Falling through even one earlier arm still skips the fallback.
    return (!tail.is_empty()
      && !matches!(tail.as_slice(), [Stmt::If(..) | Stmt::ElseIf(..)])
      && arms.iter().all(|(_, arm)| exits(arm))
      && can_lift(tail, at_end, next, bound))
    .then(|| std::mem::take(tail));
  }
  let Stmt::If(test, yes, no) = stmt else {
    return None;
  };
  // A shared action is unconditional. Keep the evaluation of the
  // test, including calls and any observable lookup, ahead of it.
  if matches!(yes.as_slice(), [Stmt::Call { .. } | Stmt::Set(..)])
    && yes == no
    && !super::unused::keeps_skipped_arm(test)
    && (can_move(yes, false) || supplies_next(yes, next))
  {
    share_stores(no, yes);
    let tail = std::mem::take(no);
    *stmt = super::unused::discard(test);
    return Some(tail);
  }
  // A single nested conditional already prints as an elseif.
  if yes.is_empty() || no.is_empty() || matches!(no.as_slice(), [Stmt::If(..) | Stmt::ElseIf(..)]) {
    return None;
  }
  let bound = bound | test.reads();
  if !test.retains_write()
    && !test.retains_negation()
    && !super::unused::keeps_skipped_arm(test)
    && no.len() == 1
    && exits(no)
    && (yes.len() > 1 || !exits(yes))
    && !moves_lookup_before_closure(yes, no)
    && (can_move_into(yes, at_end, Some(bound))
      || simple_exit(no) && can_lift(yes, at_end, next, bound))
  {
    test.expr = std::mem::replace(&mut test.expr, Expr::Nil).inverted_test();
    std::mem::swap(yes, no);
  } else if !exits(yes) || !can_lift(no, at_end, next, bound) {
    return None;
  }
  Some(std::mem::take(no))
}

// Only move a suffix past a branch boundary when the prefix cannot
// declare a local, close an upvalue or introduce another entry point.
// Structural equality includes call bases, open results and return bases.
fn movable_action(stmt: &Stmt, at_end: bool) -> bool {
  match stmt {
    Stmt::Call { .. } => true,
    Stmt::Set(to, _) => to.declaration.is_none() && can_move(std::slice::from_ref(stmt), false),
    Stmt::Return { .. } | Stmt::Break => at_end,
    _ => false,
  }
}

fn split_tail(
  arms: &mut [&mut Vec<Stmt>],
  tail: &mut Vec<Stmt>,
  following: &[Stmt],
) -> Option<Vec<Stmt>> {
  // With no fallback the next statements already form an implicit
  // alternative. Leave full guards in a chain so later arms stay flat.
  if tail.is_empty() {
    if matches!(following.last(), Some(Stmt::Return { .. } | Stmt::Break)) {
      let guard = arms.len() > 1;
      for arm in arms.iter_mut().rev() {
        let Some(prefix) = arm.strip_suffix(following) else {
          break;
        };
        if (!guard || !prefix.is_empty())
          && can_move(prefix, false)
          && following.iter().all(|s| movable_action(s, true))
        {
          arm.truncate(prefix.len());
        }
      }
    }
    return None;
  }
  let at_end =
    following.is_empty() || matches!(following,[Stmt::Return { values, .. }] if values.is_empty());
  let mut count = 0;
  for (i, stmt) in tail.iter().rev().enumerate() {
    if !movable_action(stmt, at_end)
      || arms
        .iter()
        .any(|arm| arm.len() <= i || &arm[arm.len() - 1 - i] != stmt)
    {
      break;
    }
    count += 1;
  }
  if count == 0
    || (arms.len() > 1 && arms.iter().any(|arm| arm.len() == count) && tail.len() > count)
    || !can_move(&tail[..tail.len() - count], false)
    || !arms
      .iter()
      .all(|arm| can_move(&arm[..arm.len() - count], false))
  {
    return None;
  }
  for arm in arms {
    arm.truncate(arm.len() - count);
  }
  Some(tail.split_off(tail.len() - count))
}

pub(super) fn share_tails(body: &mut Vec<Stmt>) {
  let movable = |test: &Condition| {
    test.explicit_skip().is_none()
      && !test.retains_write()
      && !super::unused::keeps_skipped_arm(test)
  };
  let mut edits = Vec::new();
  for i in 0..body.len() {
    let (stmt, rest) = body[i..].split_first_mut().unwrap();
    let tail = match stmt {
      Stmt::If(test, yes, no) if movable(test) => split_tail(&mut [yes], no, rest),
      Stmt::ElseIf(arms, last) if !arms.is_empty() && arms.iter().all(|(t, _)| movable(t)) => {
        let mut branches: Vec<_> = arms.iter_mut().map(|(_, b)| b).collect();
        split_tail(&mut branches, last, rest)
      }
      _ => continue,
    };
    if let Some(tail) = tail {
      edits.push((i, tail));
    }
  }
  insert_tails(body, edits);
}

// Keep the optional following return separate. Both alternatives can
// bypass it, even when the compiler appended it to the function.
pub(super) fn lift_exits(
  body: &mut Vec<Stmt>,
  following: &mut Option<Stmt>,
  preserve_last: bool,
  incoming: Registers,
) {
  let mut edits = Vec::new();
  let end = body.len();
  for i in 0..end {
    if preserve_last && i + 1 == end {
      break;
    }
    let (stmt, rest) = body[i..].split_first_mut().unwrap();
    let next = rest.first().or(following.as_ref());
    if let Some(tail) = take_continuation(stmt, i + 1 == end, next, incoming) {
      if exits(&tail) {
        *following = None;
      }
      edits.push((i, tail));
    }
  }
  insert_tails(body, edits);
}

fn insert_tails(body: &mut Vec<Stmt>, edits: Vec<(usize, Vec<Stmt>)>) {
  if edits.is_empty() {
    return;
  }
  let end = body.len();
  let mut original = std::mem::take(body).into_iter();
  body.reserve(end + edits.iter().map(|(_, tail)| tail.len()).sum::<usize>());
  let mut offset = 0;
  for (i, tail) in edits {
    body.extend(original.by_ref().take(i + 1 - offset));
    body.extend(tail);
    offset = i + 1;
  }
  body.extend(original);
  body.retain(|stmt| !matches!(stmt, Stmt::Empty));
}

#[test]
fn only_the_last_alternative_can_share_an_empty_failure_path() {
  let test = |r| Condition::synthetic(Expr::Reg(r));
  let chain = |tail| {
    vec![Stmt::ElseIf(
      vec![
        (test(0), vec![Stmt::Break]),
        (test(1), vec![Stmt::If(test(2), vec![Stmt::Break], vec![])]),
      ],
      tail,
    )]
  };
  let mut body = chain(vec![]);
  combine_tests(&mut body);
  let [Stmt::ElseIf(arms, _)] = &body[..] else {
    panic!("{body:?}")
  };
  assert!(matches!(arms[1].0.expr, Expr::Binary("and", ..)));
  assert_eq!(arms[1].1, [Stmt::Break]);

  // When test 1 succeeds but test 2 fails the final else must not run.
  let distinct = || {
    chain(vec![Stmt::Return {
      values: vec![],
      site: None,
    }])
  };
  let mut fallback = distinct();
  combine_tests(&mut fallback);
  assert_eq!(fallback, distinct());

  // An identical first and last action can be shared. Test 2 still
  // belongs inside the middle arm and can fall through on its own.
  let mut shared = chain(vec![Stmt::Break]);
  combine_tests(&mut shared);
  assert_eq!(
    shared,
    [Stmt::If(
      test(0).map_expr(Expr::inverted_test).and(test(1)),
      vec![Stmt::If(test(2), vec![Stmt::Break], vec![])],
      vec![Stmt::Break],
    )]
  );
}
