//! Backwards transfer of register liveness through structured statements.
use crate::ir::{Capture, Expr, Stmt};
use crate::registers::{slot as bit, Registers as Live};
use Expr::*;

impl Expr {
  pub fn reads(&self) -> Live {
    match self {
      Reg(r) | RetainedLocal(r) => bit(*r),
      Field(a, b) | Binary(_, a, b, _) => a.reads() | b.reads(),
      Call(f, args, _) | Method(f, _, args, _) => f.reads() | reads(args),
      Unary(_, a) | Spread(a) | SingleResult(a) => a.reads(),
      Table { fields, .. } => fields.iter().fold(Live::EMPTY, |m, (k, v)| {
        m | k.as_ref().map_or(Live::EMPTY, Expr::reads) | v.reads()
      }),
      Closure { captures, .. } => captures.iter().fold(Live::EMPTY, |m, c| {
        if let Capture::Local(r) = c {
          m | bit(*r)
        } else {
          m
        }
      }),
      _ => Live::EMPTY,
    }
  }
}

pub(super) fn reads(values: &[Expr]) -> Live {
  values.iter().fold(Live::EMPTY, |m, x| m | x.reads())
}

pub(crate) fn before(body: &[Stmt], after: Live, on_break: Live) -> Live {
  body
    .iter()
    .rev()
    .fold(after, |live, s| live_in(s, live, on_break))
}
fn loop_live(body: &[Stmt], exit: Live, defs: Live) -> Live {
  let mut live = exit;
  loop {
    let next = live | (before(body, live, exit) & !defs);
    if next == live {
      return live;
    }
    live = next;
  }
}
// Values that must still exist after evaluating a statement's operands.
pub(super) fn through(stmt: &Stmt, after: Live, on_break: Live) -> Live {
  match stmt {
    Stmt::Set(lhs, _) => lhs.iter().fold(after, |m, v| match v {
      Reg(r) | RetainedLocal(r) => m & !bit(*r),
      _ => m,
    }),
    Stmt::Return {
      site: Some(site), ..
    } => site.reserved,
    Stmt::Return { .. } => Live::EMPTY,
    Stmt::Break => on_break,
    Stmt::Label(_) => after,
    Stmt::Goto { live, .. } => *live,
    Stmt::If(_, yes, no) => before(yes, after, on_break) | before(no, after, on_break),
    Stmt::ElseIf(arms, tail) => {
      let mut live = before(tail, after, on_break);
      for (i, (test, body)) in arms.iter().enumerate() {
        live |= before(body, after, on_break);
        if i != 0 {
          live |= test.reads();
        }
      }
      live
    }
    Stmt::Locals(slots, b, ..) => {
      (after & *slots) | (before(b, after & !*slots, on_break) & !*slots)
    }
    Stmt::For(r, _, body, _) => loop_live(body, after, bit(*r)),
    Stmt::Each(r, n, _, body, _) => loop_live(
      body,
      after,
      (*r..r + n).fold(Live::EMPTY, |m, i| m | bit(i)),
    ),
    // The first predicate of a one-pass repeat is evaluated once, with
    // every break leading directly to the code after the repeat.
    Stmt::Repeat(body, condition, None, None) if matches!(condition.expr, Bool(true)) => {
      match body.as_slice() {
        [first @ Stmt::If(..), rest @ ..] => through(first, before(rest, after, after), after),
        _ => before(body, after, after),
      }
    }
    Stmt::Repeat(body, cond, _, base) => {
      let tested = cond.reads() & !crate::ir::repeat_test_bindings(body, *base);
      let mut head = Live::EMPTY;
      loop {
        let next = head | before(body, tested | after | head, after);
        if next == head {
          return head;
        }
        head = next;
      }
    }
    Stmt::While(setup, cond, body, ..) => {
      // Both the first test and every back edge run the setup. Even
      // on the zero-iteration path it can replace a value needed at exit.
      let mut head = Live::EMPTY;
      loop {
        let next = head
          | before(
            setup,
            cond.reads() | after | before(body, head, after),
            after,
          );
        if head == next {
          return head;
        }
        head = next;
      }
    }
    _ => after,
  }
}
pub(super) fn closure_destination(lhs: &[Expr], rhs: &[Expr]) -> Live {
  match (lhs, rhs) {
    ([Reg(r)], [Closure { .. }]) => bit(*r),
    _ => Live::EMPTY,
  }
}

pub(super) fn live_in(stmt: &Stmt, after: Live, on_break: Live) -> Live {
  through(stmt, after, on_break)
    | match stmt {
      Stmt::Set(lhs, v) => {
        // CLOSURE replaces its destination before binding a recursive upvalue.
        (reads(v) & !closure_destination(lhs, v))
          | lhs
            .iter()
            .filter(|v| matches!(v, Field(..) | RetainedLocal(_)))
            .fold(Live::EMPTY, |m, x| m | x.reads())
      }
      Stmt::Return { values: v, .. } | Stmt::Each(_, _, v, ..) | Stmt::For(_, v, ..) => reads(v),
      Stmt::Repeat(body, condition, None, None) if matches!(condition.expr, Bool(true)) => {
        match body.first() {
          Some(Stmt::If(test, ..)) => test.reads(),
          _ => Live::EMPTY,
        }
      }
      Stmt::If(c, ..) => c.reads(),
      Stmt::Call { expression: c, .. } => c.reads(),
      Stmt::ElseIf(arms, _) => arms[0].0.reads(),
      Stmt::List(r, _, v) => bit(*r) | reads(v),
      Stmt::Close { slots, .. } => *slots,
      Stmt::Break
      | Stmt::Label(_)
      | Stmt::Goto { .. }
      | Stmt::Empty
      | Stmt::Locals(..)
      | Stmt::While(..)
      | Stmt::Repeat(..) => Live::EMPTY,
    }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ir::Condition;

  #[test]
  fn setup_precedes_the_first_test_and_every_back_edge() {
    let assign = || Stmt::assign(vec![Reg(3)], vec![Reg(2)]);
    let test = || Condition::synthetic(Reg(0));
    let entry = |setup| {
      let body = vec![Stmt::assign(vec![Reg(2)], vec![Reg(4)])];
      let stmt = Stmt::While(setup, Condition::synthetic(Reg(3)), body, None);
      live_in(&stmt, bit(3), Live::EMPTY)
    };
    // The exit reads the last value of r3. The first setup defines it
    // from r2, and later iterations need r4 via the loop body.
    assert_eq!(entry(vec![assign()]), bit(2) | bit(4));
    let conditional = Stmt::If(test(), vec![assign()], vec![]);
    assert_eq!(entry(vec![conditional]), bit(0) | bit(2) | bit(3) | bit(4));
    let early = Stmt::If(test(), vec![Stmt::Break], vec![]);
    assert_eq!(
      entry(vec![early, assign()]),
      bit(0) | bit(2) | bit(3) | bit(4)
    );
  }
}
