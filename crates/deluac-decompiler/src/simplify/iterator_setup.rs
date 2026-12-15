//! Fold the producer of a generic iterator's control values into its header.

use super::before;
use super::suffix::{Consumer, SuffixEdit};
use crate::ir::{Expr, Stmt};
use crate::pass::Transform;
use crate::registers::{range, Registers as Live};

pub(super) struct FoldIteratorSetup {
  pub pins: Live,
}

impl Transform<(&Stmt, SuffixEdit<'_>)> for FoldIteratorSetup {
  type Output = bool;

  fn apply(&self, (setup, mut suffix): (&Stmt, SuffixEdit<'_>)) -> Self::Output {
    let Some(Consumer {
      statement: iterator,
      live_out: exit,
      ..
    }) = suffix.consumer()
    else {
      return false;
    };
    let (Stmt::Set(targets, values), Stmt::Each(first, _, controls, body, _)) = (setup, iterator)
    else {
      return false;
    };
    let [producer @ (Expr::Call(..) | Expr::Method(..) | Expr::Varargs)] = values.as_slice() else {
      return false;
    };
    // Lua 5.4 and later also receive a fourth closing value. In
    // Lua 5.5 its initial slot becomes the first visible iteration variable.
    let Some(&Expr::Reg(base)) = controls.first() else {
      return false;
    };
    let Some(offset) = controls.len().checked_sub(targets.len()) else {
      return false;
    };
    if !matches!(controls.len(), 3 | 4)
      || targets.len() < 2
      || !controls
        .iter()
        .enumerate()
        .all(|(i, x)| *x == Expr::Reg(base + i))
      || controls[offset..] != targets[..]
      || (before(body, exit, exit) | self.pins) & range(base, *first) != Live::EMPTY
    {
      return false;
    }
    controls.truncate(offset);
    controls.push(Expr::Spread(Box::new(producer.clone())));
    true
  }
}
