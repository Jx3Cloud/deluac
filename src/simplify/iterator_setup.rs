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
    let Some(base) = first.checked_sub(3) else {
      return false;
    };
    // A leading generator can already occupy the first control slot
    // in "for k, v in next, ...". Only fold the suffix from the producer.
    let offset = match targets.len() {
      2 => 1,
      3 => 0,
      _ => return false,
    };
    if controls.as_slice() != [Expr::Reg(base), Expr::Reg(base + 1), Expr::Reg(base + 2)]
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
