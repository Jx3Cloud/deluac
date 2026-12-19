//! Recover guards whose two exits reach the same scalar operand.
use crate::ir::{binary, Condition, Expr, Stmt};
use crate::pass::Transform;
use crate::registers::Registers as Live;
use crate::simplify::suffix::SuffixEdit;
use crate::source::OptimizationLevel;
use Expr::*;

// A positional field stays in its own register until SETLIST. When a
// record intervenes it can still be an assignment in the suffix.
fn list_entry<'a>(
  stmt: &'a mut Stmt,
  later: &[(Stmt, Live)],
) -> Option<(usize, usize, &'a mut Expr)> {
  match stmt {
    Stmt::List(owner, _, values) => {
      // Earlier entries have yet to be substituted by the reverse sweep.
      let i = values
        .iter()
        .zip(*owner + 1..)
        .position(|(v, slot)| !matches!(v, Reg(r) if *r == slot))?;
      Some((*owner, *owner + 1 + i, &mut values[i]))
    }
    Stmt::Set(to, from) if to.attributes.is_empty() && !to.declares_globals => {
      let ([Reg(slot)], [value]) = (to.as_slice(), from.as_mut_slice()) else {
        return None;
      };
      for (next, after) in later.iter().rev() {
        match next {
          Stmt::Set(dst, _)
            if dst
              .iter()
              .all(|t| matches!(t, Field(..)) || matches!(t, Reg(r) if r > slot)) => {}
          Stmt::List(owner, _, values) if *slot > *owner && !after.contains(*slot) => {
            let item = values.get(*slot - *owner - 1)?;
            return matches!(item, Reg(r) if r == slot).then_some((*owner, *slot, value));
          }
          _ => return None,
        }
      }
      None
    }
    _ => None,
  }
}

fn join_list_guard(
  mode: OptimizationLevel,
  test: &Condition,
  yes: &[Stmt],
  owner: usize,
  slot: usize,
  value: &mut Expr,
) -> bool {
  // A spread is an open result group. Putting it behind "or" would
  // silently truncate it to one result.
  if matches!(value, Spread(_))
    || !(matches!(value, Call(.., base) | Method(.., base) if *base == slot)
      || matches!(test.tested_value(), Reg(r) if *r == slot)
      || test.prepared_inputs().contains(slot)
      || test.reads() & !Live::below(owner) == Live::EMPTY)
  {
    return false;
  }
  // A register inside the list frame can still be supplied by a call
  // or lookup earlier in the sweep. Only discard tests of outer values.
  let pure = |term: &Condition| {
    term.reads() & !Live::below(owner) == Live::EMPTY
      && term.callback_free()
      && !term.retains_write()
      && !term.retains_frame()
  };
  let mut discard = mode == OptimizationLevel::Readable && pure(test);
  let mut condition = test.expr.clone();
  let mut nested = yes;
  while let [Stmt::If(inner, left, right)] = nested {
    if !right.is_empty() {
      return false;
    }
    discard &= pure(inner);
    condition = binary("and", condition, inner.expr.clone());
    nested = left;
  }
  if !nested.is_empty() {
    return false;
  }
  if !discard {
    let fallback = std::mem::replace(value, Nil);
    *value = binary("or", binary("and", condition, Nil), fallback);
  }
  true
}

// In "test and nil or value", both outcomes lead straight to the
// fallback. Keep the test with the argument or record that consumes it.
pub(in crate::simplify) struct FoldNilFallbackGuard(pub OptimizationLevel);

impl Transform<(&Stmt, SuffixEdit<'_>)> for FoldNilFallbackGuard {
  type Output = bool;

  fn apply(&self, (statement, mut suffix): (&Stmt, SuffixEdit<'_>)) -> bool {
    let Stmt::If(test, yes, no) = statement else {
      return false;
    };
    if !no.is_empty() {
      return false;
    }
    let Some(consumer) = suffix.consumer() else {
      return false;
    };
    if let Some((owner, slot, entry)) = list_entry(consumer.statement, consumer.later) {
      return join_list_guard(self.0, test, yes, owner, slot, entry);
    }
    if !yes.is_empty() || self.0 != OptimizationLevel::Roundtrip {
      return false;
    }
    let value = match consumer.statement {
      // The prefix operands of a concatenation can be loaded before
      // the guard. Keep their evaluation order and wrap just the next
      // operand, even if the concatenation becomes a method receiver.
      Stmt::Set(_, from) if matches!(from.as_slice(), [Binary("..", ..)]) => {
        let [Binary("..", left, rest, Some(base))] = from.as_mut_slice() else {
          return false;
        };
        let Reg(tested) = test.expr else {
          return false;
        };
        if !matches!(left.as_ref(), Reg(r) if r == base) || tested <= *base {
          return false;
        }
        let mut part = rest.as_mut();
        for expected in *base + 1..tested {
          let Binary("..", first, more, None) = part else {
            return false;
          };
          if !matches!(first.as_ref(), Reg(r) if *r == expected) {
            return false;
          }
          part = more.as_mut();
        }
        match part {
          Binary("..", first, _, None) => first.as_mut(),
          value => value,
        }
      }
      Stmt::Set(to, from) => {
        // A record's value uses the slot immediately above the table.
        let ([Field(table, key)], [value @ (Field(..) | Binary("or", ..))]) =
          (to.as_slice(), from.as_mut_slice())
        else {
          return false;
        };
        if !matches!((table.as_ref(), key.as_ref(), &test.expr), (Reg(owner), K(_), Reg(slot)) if *slot == *owner + 1)
        {
          return false;
        }
        value
      }
      Stmt::Call {
        expression: Call(callee, args, base),
        ..
      } if matches!(callee.as_ref(), Reg(r) if r == base) => {
        // Earlier operands still refer to their respective argument slots.
        let Some((_, value)) = args
          .iter_mut()
          .enumerate()
          .find(|(i, arg)| !matches!(arg, Reg(r) if *r == *base + 1 + *i))
        else {
          return false;
        };
        value
      }
      _ => return false,
    };
    // A trailing spread must keep its original result count.
    if matches!(value, Spread(_)) {
      return false;
    }
    let guard = binary("and", test.expr.clone(), Nil);
    *value = binary("or", guard, std::mem::replace(value, Nil));
    true
  }
}
