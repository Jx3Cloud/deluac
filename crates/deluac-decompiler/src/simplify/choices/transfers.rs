//! Recover fallthrough, loop exits and guards from forward transfers.
//! Match targets before simplifying the nested conditions. Once the
//! children have their final shapes, fold any remaining iteration guards.

use crate::ir::{Expr, LocalScopeEnd, Stmt};
use crate::registers::Registers;

// A lexical exit can close open bindings. Do not replace a jump that
// also carries a binding out of its original scope.
fn lexical_jump(stmt: &Stmt, target: usize) -> bool {
  matches!(stmt, Stmt::Goto { label, site, .. }
    if *label == target && site.scope.is_none_or(|s| s.escaped == Registers::EMPTY))
}

// The next step after this inner loop is the target. A break leaves
// the same locals and skips a repeat loop's test. A deeper loop has
// a different break target and must retain its explicit transfer.
fn break_to_exit(body: &mut [Stmt], target: usize) {
  for stmt in body {
    match stmt {
      step if lexical_jump(step, target) => *step = Stmt::Break,
      Stmt::If(_, a, b) => {
        break_to_exit(a, target);
        break_to_exit(b, target);
      }
      Stmt::ElseIf(arms, tail) => {
        for (_, a) in arms {
          break_to_exit(a, target);
        }
        break_to_exit(tail, target);
      }
      Stmt::Locals(_, inner, _) => break_to_exit(inner, target),
      _ => {}
    }
  }
}

// A jump to the loop's terminal label may only skip lexical closes.
// Falling through leaves the same scopes in the same order. Stop at
// a cell update, a label, or a nested loop with its own continuation.
fn fallthrough(body: &mut Vec<Stmt>, target: usize) {
  fallthrough_at(body, body.len(), target)
}

fn fallthrough_at(body: &mut Vec<Stmt>, end: usize, target: usize) {
  let Some(i) = body[..end]
    .iter()
    .rposition(|s| !matches!(s, Stmt::Close { slots, .. } if *slots == Registers::EMPTY))
  else {
    return;
  };
  match &mut body[i] {
    step if lexical_jump(step, target) => {
      body.remove(i);
    }
    Stmt::Locals(
      _,
      b,
      LocalScopeEnd::Inferred | LocalScopeEnd::Shared | LocalScopeEnd::Explicit,
    ) => fallthrough(b, target),
    Stmt::If(_, yes, no) => {
      fallthrough(yes, target);
      fallthrough(no, target);
    }
    Stmt::ElseIf(arms, tail) => {
      for (_, arm) in arms {
        fallthrough(arm, target);
      }
      fallthrough(tail, target);
    }
    Stmt::For(_, _, inner, scope) | Stmt::Each(_, _, _, inner, scope)
      if scope.label != Some(target) =>
    {
      break_to_exit(inner, target)
    }
    Stmt::While(_, _, inner, _) | Stmt::Repeat(inner, ..) => break_to_exit(inner, target),
    _ => {}
  }
}

// A label in the middle of a block can be the exit of the preceding
// loop. Keep it when another transfer (including a back edge) survives.
// A while's setup shares labels with its body, so handle those together.
pub(super) fn simplify_labels(body: &mut Vec<Stmt>, setup: &[Stmt]) {
  let mut found = false;
  for index in (0..body.len()).rev() {
    if let Stmt::Label(target) = body[index] {
      fallthrough_at(body, index, target);
      found = true;
    }
  }
  if found {
    let mut used = std::collections::HashSet::new();
    for b in [setup, body.as_slice()] {
      Stmt::visit(b, |s| {
        if let Stmt::Goto { label, .. } = s {
          used.insert(*label);
        }
      });
    }
    body.retain(|s| !matches!(s, Stmt::Label(l) if !used.contains(l)));
  }
}

pub(super) fn simplify_iteration_exit(stmt: &mut Stmt) {
  if let Stmt::While(setup, _, body, _) = stmt {
    simplify_labels(body, setup);
  }
  if let Stmt::Locals(_, body, LocalScopeEnd::Label(target)) = stmt {
    fallthrough(body, *target);
  }
  if let Stmt::For(_, _, body, scope) | Stmt::Each(_, _, _, body, scope) = stmt {
    if let Some(label) = scope.label {
      fallthrough(body, label);
    }
  }
}

// Avoid trading a list of skips for deeply nested conditions. Keep
// every jump if a nested loop or a label still needs the original path.
fn guard_remainder(body: &mut Vec<Stmt>, target: usize) -> bool {
  let mut incoming = 0;
  Stmt::visit(body, |s| {
    if matches!(s, Stmt::Goto { label, .. } if *label == target) {
      incoming += 1;
    }
  });
  incoming == 0 || guard_suffix(body, Skip::Label(target), incoming)
}

#[derive(Clone, Copy)]
enum Skip {
  Label(usize),
  Break,
}

// A break from a one-pass repeat skips the remaining work exactly
// like a jump to the block's end. Preserve any nested loop exits.
pub(super) fn one_pass(body: &mut Vec<Stmt>) -> bool {
  let incoming = crate::ir::free_breaks(body);
  incoming == 0 || guard_suffix(body, Skip::Break, incoming)
}

fn can_guard(stmt: &Stmt, target: Skip) -> bool {
  let Stmt::If(test, yes, no) = stmt else {
    return false;
  };
  // Negating a call in a test only reverses its branch. The call
  // still writes one result at the same base and keeps its frame.
  let call =
    !test.retains_arms() && matches!(test.tested_value(), Expr::Call(..) | Expr::Method(..));
  let invert = !test.retains_write() && !test.retains_negation() && (!test.retains_frame() || call);
  no.is_empty()
    && (yes.len() > 1 || invert)
    && yes.last().is_some_and(|last| match target {
      Skip::Label(label) => lexical_jump(last, label),
      Skip::Break => matches!(last, Stmt::Break),
    })
}

fn can_move_tail(tail: &[Stmt]) -> bool {
  !tail.is_empty()
    && !tail
      .iter()
      .any(|s| matches!(s, Stmt::Close { .. } | Stmt::Label(_)))
}

fn guard_tail(stmt: &mut Stmt, tail: Vec<Stmt>) {
  let Stmt::If(test, yes, no) = stmt else {
    unreachable!()
  };
  yes.pop();
  test.use_lexical_else();
  if yes.is_empty() {
    test.expr = std::mem::replace(&mut test.expr, Expr::Nil).inverted_test();
    *yes = tail;
  } else {
    *no = tail;
  }
}

// Lua can thread a nested test through the final goto. When the
// test and the action both leave through that jump, the test only
// guards the action.
fn guarded_action(arm: &[Stmt], target: usize) -> bool {
  matches!(arm, [guard @ Stmt::If(_, yes, _), rest @ .., last]
    if yes.len() == 1 && lexical_jump(last, target) && can_guard(guard, Skip::Label(target)) && can_move_tail(rest))
}

// Consecutive actions that all leave the iteration form a flat
// elseif chain. Account for every incoming jump before changing it.
fn fold_action_chain(body: &mut Vec<Stmt>, end: usize, target: usize, incoming: usize) -> bool {
  fn exits(arm: &[Stmt], target: usize) -> bool {
    match arm.last() {
      Some(Stmt::Locals(
        _,
        inner,
        LocalScopeEnd::Shared | LocalScopeEnd::Inferred | LocalScopeEnd::Explicit,
      )) => exits(inner, target),
      Some(last) => arm.len() > 1 && lexical_jump(last, target),
      _ => false,
    }
  }
  let count = |stmt: &Stmt| match stmt {
    Stmt::If(_, yes, no) if no.is_empty() && exits(yes, target) => {
      1 + usize::from(guarded_action(yes, target))
    }
    Stmt::ElseIf(arms, no) if no.is_empty() && arms.iter().all(|(_, a)| exits(a, target)) => {
      arms.len()
        + arms
          .iter()
          .filter(|(_, a)| guarded_action(a, target))
          .count()
    }
    _ => 0,
  };
  let Some(start) = body[..end].iter().position(|s| count(s) > 0) else {
    return false;
  };
  let mut after = start;
  let mut total = 0;
  for n in body[start..end].iter().map(count).take_while(|&n| n > 0) {
    after += 1;
    total += n;
  }
  // A final guard can cover one more jump without nesting the chain.
  if total < 2 || total + 1 < incoming || !can_move_tail(&body[after..end]) {
    return false;
  }
  let mut tail = body.drain(after..end).collect();
  if total < incoming && !guard_suffix(&mut tail, Skip::Label(target), 1) {
    body.splice(after..after, tail);
    return false;
  }
  let mut actions = Vec::with_capacity(total);
  for stmt in body.drain(start..after) {
    match stmt {
      Stmt::If(test, yes, _) => actions.push((test, yes)),
      Stmt::ElseIf(arms, _) => actions.extend(arms),
      _ => unreachable!(),
    }
  }
  for (test, action) in &mut actions {
    test.use_lexical_else();
    let guarded = guarded_action(action, target);
    fallthrough(action, target);
    if guarded {
      let tail = action.split_off(1);
      guard_tail(&mut action[0], tail);
    }
  }
  let mut chain = Stmt::ElseIf(actions, tail);
  super::guards::collect_alternatives(&mut chain);
  body.insert(start, chain);
  true
}

// Keep preceding declarations in their original scope. An empty
// CLOSE at the label already belongs to the iterator's lexical exit.
fn guard_suffix(body: &mut Vec<Stmt>, target: Skip, incoming: usize) -> bool {
  let end = match target {
    Skip::Label(label) => {
      let end = body.iter().rposition(|s| {
        !matches!(s, Stmt::Close { pc, slots, .. } if *pc >= label && *slots == Registers::EMPTY)
      }).map_or(0, |i| i+1);
      if incoming > 1 && fold_action_chain(body, end, label, incoming) {
        return true;
      }
      end
    }
    Skip::Break => body.len(),
  };
  let Some(index) = body[..end].iter().position(|s| can_guard(s, target)) else {
    return match body[..end].last_mut() {
      Some(Stmt::Locals(
        _,
        nested,
        LocalScopeEnd::Shared | LocalScopeEnd::Inferred | LocalScopeEnd::Explicit,
      )) => guard_suffix(nested, target, incoming),
      _ => false,
    };
  };
  if incoming > 2 || !can_move_tail(&body[index + 1..end]) {
    return false;
  }
  // All incoming jumps must disappear together. Restore the original
  // suffix if any guard would leave a jump to the label behind.
  let mut tail = body.drain(index + 1..end).collect();
  if incoming > 1 && !guard_suffix(&mut tail, target, incoming - 1) {
    body.splice(index + 1..index + 1, tail);
    return false;
  }
  guard_tail(&mut body[index], tail);
  true
}

pub(super) fn fold_guards(stmt: &mut Stmt) {
  if let Stmt::Locals(_, body, end) = stmt {
    if let LocalScopeEnd::Label(target) = *end {
      if guard_remainder(body, target) {
        *end = LocalScopeEnd::Explicit;
      }
    }
    return;
  }
  if let Stmt::While(setup, _, body, _) = stmt {
    if let Some(&Stmt::Label(target)) = body.last() {
      if !Stmt::any_in(
        setup,
        |s| matches!(s, Stmt::Goto { label, .. } if *label == target),
      ) {
        body.pop();
        if !guard_remainder(body, target) {
          body.push(Stmt::Label(target));
        }
      }
    }
  }
  if let Stmt::For(_, _, body, scope) | Stmt::Each(_, _, _, body, scope) = stmt {
    if scope
      .label
      .is_some_and(|label| guard_remainder(body, label))
    {
      scope.label = None;
    }
    if scope.label.is_none() {
      while matches!(body.last(), Some(Stmt::Close{slots, ..}) if *slots == Registers::EMPTY) {
        body.pop();
      }
    }
  }
}
