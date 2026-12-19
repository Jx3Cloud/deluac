//! Turn a private result assigned just before a break into a return.
use super::{guards, ReadableChoices};
use crate::ir::{Condition, Expr, Stmt};
use Expr::*;

fn assignment(stmt: &Stmt, slot: usize) -> Option<&Expr> {
  let Stmt::Set(to, from) = stmt else {
    return None;
  };
  let ([Reg(dst) | RetainedLocal(dst)], [value]) = (to.as_slice(), from.as_slice()) else {
    return None;
  };
  (*dst == slot
    && to.attributes.is_empty()
    && !to.declares_globals
    && !value.reads().contains(slot))
  .then_some(value)
}

fn independent(test: &Condition, slot: usize) -> bool {
  !test.reads().contains(slot) && !test.retains_write()
}

// Every use must be an exit of this loop. A break in a nested loop
// has a different destination, so never follow it into that loop.
fn exits(
  block: &[Stmt],
  slot: usize,
  options: ReadableChoices<'_>,
  guard: Option<&Condition>,
) -> Option<usize> {
  let mut count = 0;
  let mut rest = block;
  if let [prefix @ .., write, Stmt::Break] = rest {
    if let Some(value) = assignment(write, slot) {
      match value {
        Reg(r) | RetainedLocal(r) if !options.observable.contains(*r) => {}
        // An immediately preceding call already needed space for
        // a result above these locals. A scalar return fits there.
        Nil | Bool(_) | K(_)
          if prefix.is_empty()
            && guard.is_some_and(|test| matches!(test.tested_value(), Call(..) | Method(..))) => {}
        Nil | Bool(_) | K(_) | Field(..) | Call(..) | Method(..) | Varargs => {
          // An immediate return can reserve an extra slot above
          // the loop's locals. A prior lookup can see that slot.
          if options.observed_stack_limit().is_some()
            || matches!(write, Stmt::Set(to, _) if to.range()
              .and_then(|span| options.evaluation.frames.get(span.start))
              .is_some_and(|frame| frame.observed))
          {
            return None;
          }
        }
        _ => return None,
      }
      rest = prefix;
      count = 1;
    }
  }
  for stmt in rest {
    match stmt {
      Stmt::If(test, yes, no) => {
        if !independent(test, slot) {
          return None;
        }
        count += exits(yes, slot, options, Some(test))? + exits(no, slot, options, Some(test))?;
      }
      Stmt::ElseIf(arms, no) => {
        for (test, yes) in arms {
          if !independent(test, slot) {
            return None;
          }
          count += exits(yes, slot, options, Some(test))?;
        }
        count += exits(no, slot, options, None)?;
      }
      Stmt::Locals(slots, inner, _) => {
        if slots.contains(slot) {
          return None;
        }
        count += exits(inner, slot, options, None)?;
      }
      _ if stmt.free_registers().contains(slot) => return None,
      _ => {}
    }
  }
  Some(count)
}

fn return_matches(block: &mut Vec<Stmt>, slot: usize) {
  if let [.., write, Stmt::Break] = block.as_mut_slice() {
    if assignment(write, slot).is_some() {
      let Stmt::Set(_, values) = write else {
        unreachable!()
      };
      let value = values.pop().expect("validated single assignment");
      // The assignment consumed just one value, even for a final call.
      let result = match value {
        Call(..) | Method(..) | Varargs => SingleResult(Box::new(value)),
        _ => value,
      };
      *write = Stmt::synthetic_return(vec![result]);
      block.pop();
    }
  }
  for stmt in block {
    match stmt {
      Stmt::If(_, yes, no) => {
        return_matches(yes, slot);
        return_matches(no, slot);
      }
      Stmt::ElseIf(arms, no) => {
        for (_, yes) in arms {
          return_matches(yes, slot);
        }
        return_matches(no, slot);
      }
      Stmt::Locals(_, inner, _) => return_matches(inner, slot),
      _ => {}
    }
  }
}

pub(super) fn simplify(body: &mut Vec<Stmt>, options: ReadableChoices<'_>) {
  let [prefix @ .., stmt, ret @ Stmt::Return { .. }] = body.as_mut_slice() else {
    return;
  };
  let Some(Reg(r) | RetainedLocal(r)) = super::returned_value(std::slice::from_ref(ret)) else {
    return;
  };
  let slot = *r;
  let block = match stmt {
    // A generic loop's fourth value may have a __close method. The
    // break discards the iteration variables before calling it. A
    // return can keep those references alive through the callback.
    Stmt::Each(_, _, controls, ..)
      if options.function.language.closing_variables
        && (controls.len() >= 4 || matches!(controls.last(), Some(Spread(_)))) =>
    {
      return;
    }
    Stmt::For(_, bounds, block, frame) | Stmt::Each(_, _, bounds, block, frame)
      if frame.base > slot
        && frame.label.is_none()
        && !bounds.iter().any(|v| v.reads().contains(slot)) =>
    {
      block
    }
    Stmt::While(setup, test, block, None) if setup.is_empty() && independent(test, slot) => block,
    Stmt::Repeat(block, test, None, _) if independent(test, slot) => block,
    _ => return,
  };
  let explicit = prefix.last().and_then(|stmt| assignment(stmt, slot));
  let default = match explicit {
    Some(value @ (Nil | Bool(_) | K(_))) => value.clone(),
    None if options.implicit_nil.contains(slot) => Nil,
    _ => return,
  };
  let prior = &prefix[..prefix.len() - usize::from(explicit.is_some())];
  if (options.observable | options.reserved).contains(slot)
    || prior.iter().any(|s| s.free_registers().contains(slot))
    || !prior.is_empty() && (options.stack_limit().is_some() || guards::transfer(prior))
    || guards::transfer(block)
  {
    return;
  }
  if !matches!(exits(block, slot, options, None), Some(1..)) {
    return;
  }
  return_matches(block, slot);
  *ret = Stmt::synthetic_return(vec![default]);
  if explicit.is_some() {
    body.remove(body.len() - 3);
  }
}
