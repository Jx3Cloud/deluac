//! Replace the final test of a private iteration flag with direct exits.
use super::{guards, loops, ReadableChoices};
use crate::ir::{Expr, LocalScopeEnd, Stmt, UnaryOp};
use crate::registers::Registers;

fn writes(stmt: &Stmt, slot: usize, value: bool) -> bool {
  let Stmt::Set(to, values) = stmt else {
    return false;
  };
  to.attributes.is_empty()
    && !to.declares_globals
    && matches!(to.as_slice(),[Expr::Reg(r) | Expr::RetainedLocal(r)] if *r == slot)
    && matches!(values.as_slice(),[Expr::Bool(v)] if *v == value)
}

// Only a final assignment of true can supply the flag. An empty
// alternative still sees its initial false. Reject other uses.
fn terminal_updates(body: &[Stmt], slot: usize) -> bool {
  let Some((last, prefix)) = body.split_last() else {
    return true;
  };
  if prefix.iter().any(|s| s.free_registers().contains(slot)) {
    return false;
  }
  let tail = |arm: &[Stmt]| terminal_updates(arm, slot);
  match last {
    Stmt::Locals(slots, inner, _) => !slots.contains(slot) && tail(inner),
    Stmt::If(test, yes, no) => !test.reads().contains(slot) && tail(yes) && tail(no),
    Stmt::ElseIf(arms, no) => {
      arms
        .iter()
        .all(|(test, arm)| !test.reads().contains(slot) && tail(arm))
        && tail(no)
    }
    _ => writes(last, slot, true),
  }
}

// This path ends at the test in the same loop. A successful update
// falls through. An omitted update takes the original break.
fn direct_exits(body: &mut Vec<Stmt>) {
  match body.last_mut() {
    Some(Stmt::Locals(_, inner, _)) => direct_exits(inner),
    Some(Stmt::If(_, yes, no)) => {
      direct_exits(yes);
      direct_exits(no);
    }
    Some(Stmt::ElseIf(arms, no)) => {
      for (_, arm) in arms {
        direct_exits(arm);
      }
      direct_exits(no);
    }
    None => body.push(Stmt::Break),
    Some(Stmt::Set(..)) => {
      body.pop();
    }
    _ => unreachable!("checked by terminal_updates"),
  }
}

pub(super) fn simplify(stmt: &mut Stmt, options: ReadableChoices<'_>) {
  let Stmt::Locals(slots, body, LocalScopeEnd::Inferred | LocalScopeEnd::Shared) = stmt else {
    return;
  };
  // Reserved slots include parameters, cells and captures, even
  // when preserving the original layout of the enclosing function.
  if slots.count() != 1 || *slots & options.reserved != Registers::EMPTY {
    return;
  }
  let [init, path @ .., Stmt::If(test, yes, no)] = body.as_mut_slice() else {
    return;
  };
  let Expr::Unary(UnaryOp::Not, input) = &test.expr else {
    return;
  };
  let (Expr::Reg(slot) | Expr::RetainedLocal(slot)) = **input else {
    return;
  };
  if !slots.contains(slot)
    || !matches!(yes.as_slice(), [Stmt::Break])
    || !no.is_empty()
    || !writes(init, slot, false)
    || !test.can_use_arm_frame()
    || test.retains_negation()
    || test.jump_literal()
    || guards::transfer(path)
  {
    return;
  }
  let Some(last) = path.last_mut() else {
    return;
  };
  if matches!(last, Stmt::Repeat(_, test, None, _) if matches!(test.expr, Expr::Bool(true))) {
    loops::constant_repeat(last);
  }
  if !terminal_updates(path, slot) {
    return;
  }
  body.pop();
  direct_exits(body);
  // A callback can inspect the space left above the loop's live
  // bindings. A bare declaration reserves the same slot. Both nil
  // and the original false release anything previously held there.
  let Stmt::Set(to, values) = &mut body[0] else {
    unreachable!()
  };
  let tracked = to
    .range()
    .and_then(|site| options.evaluation.frames.get(site.start))
    .is_some_and(|frame| frame.reserves_operand || usize::from(frame.top) > slot);
  if tracked || options.choice_frame.is_some() {
    // Retain the original write site for the release verifier.
    values[0] = Expr::Nil;
  } else {
    body.remove(0);
    *slots = Registers::EMPTY;
  }
}
