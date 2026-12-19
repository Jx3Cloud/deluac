//! Join consecutive branches whose tests select the same paths.
use super::{guards::can_move_into, ReadableChoices};
use crate::ir::{Condition, Expr, Stmt};
use crate::registers::Registers;
use crate::simplify::predicates::test_relation;

pub(super) fn direct(test: &Condition) -> bool {
  test.can_use_arm_frame()
    && !test.observed_result()
    && !test.retains_write()
    && !test.jump_literal()
    && !test.has_terminal_break()
    && test.explicit_skip().is_none()
}

fn transfer(body: &[Stmt]) -> bool {
  Stmt::any_in(body, |stmt| {
    matches!(
      stmt,
      Stmt::Label(_)
        | Stmt::Locals(_, _, crate::ir::LocalScopeEnd::Label(_))
        | Stmt::Goto { .. }
        | Stmt::Close { .. }
    )
  })
}

// A new declaration at this level must go out of scope before the
// next arm begins. A write to the tested binding can change which arm
// runs next, even when the two conditions look identical.
fn can_append(body: &[Stmt], inputs: Registers, bound: Registers) -> bool {
  can_move_into(body, false, Some(bound))
    && !Stmt::any_in(body, |stmt| match stmt {
      Stmt::Set(to, _) => to.iter().any(
        |target| matches!(target, Expr::Reg(r) | Expr::RetainedLocal(r) if inputs.contains(*r)),
      ),
      Stmt::Locals(slots, _, _) => *slots & inputs != Registers::EMPTY,
      _ => false,
    })
}

pub(super) fn join(body: &mut Vec<Stmt>, options: ReadableChoices<'_>) {
  // Reuse the proof for the accumulated prefix of a long run.
  let mut extendable = None;
  body.dedup_by(|later, earlier| {
    let safe = extendable.take();
    let (Stmt::If(first, yes, no), Stmt::If(next, then_arm, else_arm)) = (earlier, later) else {
      return false;
    };
    if !direct(first) || !direct(next) {
      return false;
    }
    let inputs = first.reads();
    if inputs & options.observable != Registers::EMPTY || inputs != next.reads() {
      return false;
    }
    let Some(same) = test_relation(first, next, &options.function.constants) else {
      return false;
    };
    let extend = |arm: &[Stmt]| can_append(arm, inputs, options.reserved);
    if !safe.unwrap_or_else(|| !transfer(yes) && !transfer(no) && extend(yes) && extend(no))
      || transfer(then_arm)
      || transfer(else_arm)
    {
      return false;
    }
    extendable = Some(extend(then_arm) && extend(else_arm));
    if same {
      yes.append(then_arm);
      no.append(else_arm);
    } else {
      yes.append(else_arm);
      no.append(then_arm);
    }
    true
  });
}
