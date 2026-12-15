//! Recover local slots kept live across adjacent statements.

use super::{comparison_opcode, register_or_constant, Materialization};
use crate::bytecode::{fields, jump_target, Op, Word};
use crate::ir::{Expr, Node, Stmt, UnaryOp};
use crate::registers::Registers;

fn following_allocation(stmt: &Stmt) -> Option<usize> {
  match stmt {
    Stmt::Call { base, .. } => Some(*base),
    Stmt::Set(_, values) => match values.as_slice() {
      [Expr::Call(_, _, base) | Expr::Method(_, _, _, base)] => Some(*base),
      _ => None,
    },
    Stmt::Return { site, values } if values.len() > 1 => site.as_ref().map(|s| s.base),
    _ => None,
  }
}

fn field_read(word: Word, dst: usize, base: usize, key: &Expr) -> bool {
  matches!(fields(word), (Op::GetTable, a, b, c, _) if a == dst && b == base
    && register_or_constant(key).is_none_or(|rk| rk == c))
}

fn receiver_write(word: Word, base: usize, receiver: &Expr) -> bool {
  let (op, a, b, c, bx) = fields(word);
  if a != base {
    return false;
  }
  match (op, receiver) {
    (Op::GetUpval, Expr::Up(up)) => b == *up,
    (Op::GetGlobal, Expr::Global(global)) => bx == *global,
    (Op::GetTable, Expr::Field(table, key)) => {
      register_or_constant(table).is_none_or(|rk| rk == b)
        && register_or_constant(key).is_none_or(|rk| rk == c)
    }
    (Op::Call, Expr::Call(_, _, result) | Expr::Method(_, _, _, result)) => {
      c == 2 && *result == base
    }
    (Op::NewTable, Expr::Table { base: result, .. }) => *result == base,
    _ => false,
  }
}

pub(super) fn returned_array_base(code: &[Word], table: usize, count: usize) -> Option<usize> {
  let first = table.checked_sub(count)?;
  // A constructor that copies a contiguous block of older values into its
  // list slots was evaluated after those values were prepared.
  let [ctor, copies @ .., batch, ret] = code.get(code.len().checked_sub(count + 3)?..)? else {
    return None;
  };
  if !matches!(fields(*ctor), (Op::NewTable, dst, _, 0, _) if dst == table)
    || !matches!(fields(*batch), (Op::SetList, dst, len, 1, _) if dst == table && len == count)
    || !matches!(fields(*ret), (Op::Return, dst, 2, ..) if dst == table)
  {
    return None;
  }
  copies.iter().enumerate().all(|(index, &word)| {
    matches!(fields(word), (Op::Move, dst, src, ..) if dst == table + 1 + index && src == first + index)
  }).then_some(first)
}

fn stores_value(word: Word, target: &Expr, source: usize) -> bool {
  match (fields(word), target) {
    ((Op::Move, a, b, ..), Expr::Reg(dst) | Expr::RetainedLocal(dst)) => a == *dst && b == source,
    ((Op::SetGlobal, a, _, _, bx), Expr::Global(dst)) => a == source && bx == *dst,
    ((Op::SetUpval, a, b, ..), Expr::Up(dst)) => a == source && b == *dst,
    ((Op::SetTable, a, b, c, _), Expr::Field(receiver, key)) => {
      c == source
        && register_or_constant(receiver) == Some(a)
        && register_or_constant(key) == Some(b)
    }
    _ => false,
  }
}

// The statement fixes the end of the store. Only its own inputs and
// the allocation immediately following it can justify a retained slot.
#[derive(Clone, Copy)]
pub(super) struct WriteSite<'a> {
  before: &'a [Word],
  word: Word,
  after: &'a [Word],
  reserved: Registers,
}

impl<'a> WriteSite<'a> {
  pub fn at(node: &'a Node, end: usize) -> Option<Self> {
    let code = &node.f.code;
    let (through, after) = code.split_at_checked(end)?;
    let (&word, before) = through.split_last()?;
    Some(Self {
      before,
      word,
      after,
      reserved: node.reserved_after_test(end),
    })
  }

  fn keeps_slot(&self, slot: usize) -> bool {
    match self.after.first().copied().map(fields) {
      Some((op, a, ..))
        if op.is_plain_load()
          || op.is_operator()
          || matches!(op, Op::NewTable | Op::Call | Op::Closure | Op::Vararg) =>
      {
        a == slot + 1
      }
      Some((Op::Eq | Op::Lt | Op::Le | Op::Test, ..)) => self.reserved.contains(slot),
      _ => false,
    }
  }
}

pub(super) fn boolean_result(first: Word, second: Word) -> Option<usize> {
  let (Op::LoadBool, result, 0, 1, _) = fields(first) else {
    return None;
  };
  matches!(fields(second), (Op::LoadBool, dst, 1, 0, _) if dst == result).then_some(result)
}

fn prepares_slot(code: &[Word], value: &Expr, slot: usize) -> bool {
  // The producer can precede stores into the new table or the evaluation of
  // a field's RHS. Stop at the most recent write into the operand's slot.
  code
    .iter()
    .rev()
    .copied()
    .take_while(|word| {
      !word.op.is_test()
        && !matches!(
          word.op,
          Op::Jmp
            | Op::TailCall
            | Op::Return
            | Op::ForLoop
            | Op::ForPrep
            | Op::TForLoop
            | Op::Close
            | Op::Closure
            | Op::Vararg
        )
    })
    .find(|word| {
      let (op, dst, ..) = fields(*word);
      dst == slot
        && (op.is_plain_load() || op.is_operator() || matches!(op, Op::NewTable | Op::Call))
    })
    .is_some_and(|word| receiver_write(word, slot, value))
}

pub(super) fn stored_table_receiver<'a>(
  target: &'a Expr,
  value: &Expr,
  site: WriteSite<'_>,
) -> Option<(&'a Expr, &'a Expr, usize)> {
  let (Expr::Field(receiver, key), Expr::Table { base: table, .. }) = (target, value) else {
    return None;
  };
  let Expr::K(index) = key.as_ref() else {
    return None;
  };
  let base = receiver.frame_base()?;
  if base + 1 != *table {
    return None;
  }
  // Both the receiver and the constructor can be distinct locals. The
  // first allocation after the store still starts above both slots.
  (matches!(fields(site.word), (Op::SetTable, a, b, c, _) if a == base && b == 256 + index && c == *table)
    && site.keeps_slot(*table)
    && prepares_slot(site.before, receiver, base)
    && prepares_slot(site.before, value, *table))
  .then_some((receiver, key, base))
}

pub(super) fn stored_value_slot(target: &Expr, value: &Expr, site: WriteSite<'_>) -> Option<usize> {
  if let Expr::Binary(op, left, right, _) = value {
    let (opcode, swapped) = comparison_opcode(op)?;
    if !matches!(
      target,
      Expr::Reg(_) | Expr::RetainedLocal(_) | Expr::Global(_) | Expr::Up(_)
    ) {
      return None;
    }
    let (left, right) = if swapped {
      (right, left)
    } else {
      (left, right)
    };
    let (left, right) = (register_or_constant(left), register_or_constant(right));
    let sense = usize::from(*op != "~=");
    // The test writes a boolean into a temporary before copying it to the
    // destination. The next statement starts above that temporary.
    let words = site.before.last_chunk::<4>()?;
    let (op, a, b, c, _) = fields(words[0]);
    let result = boolean_result(words[2], words[3])?;
    return (op == opcode
      && a == sense
      && left.is_none_or(|operand| operand == b)
      && right.is_none_or(|operand| operand == c)
      && words[1].op == Op::Jmp
      && jump_target(words, 1) == Some(3)
      && stores_value(site.word, target, result)
      && site.keeps_slot(result))
    .then_some(result);
  }
  let slot = value.frame_base()?;
  (stores_value(site.word, target, slot)
    && site.keeps_slot(slot)
    && prepares_slot(site.before, value, slot))
  .then_some(slot)
}

/// A field lookup or length can write a lower local while its receiver or
/// operand still occupies the slot below the next statement's temporary area.
pub(super) fn retained_value<'a>(
  value: &'a Expr,
  target: usize,
  following: &Stmt,
  site: WriteSite<'_>,
) -> Option<Materialization<'a>> {
  use Expr::{Binary, Call, Field, Global, Method, Reg, Table, Unary, Up};
  let next = following_allocation(following)?;
  let base = next.checked_sub(1).filter(|&base| target < base)?;
  let (op, dst, ..) = fields(*site.after.first()?);
  if dst != next || !(op.is_plain_load() || op == Op::NewTable) {
    return None;
  }
  let (initializer, result) = match value {
    Field(receiver, key)
      if matches!(
        receiver.as_ref(),
        Up(_) | Global(_) | Field(..) | Call(..) | Method(..)
      ) && receiver_write(*site.before.last()?, base, receiver)
        && field_read(site.word, target, base, key) =>
    {
      (receiver, Field(Box::new(Reg(base)), key.clone()))
    }
    Unary(UnaryOp::Length, operand)
      if matches!(
        operand.as_ref(),
        Binary("or" | "and", ..) | Field(..) | Call(..) | Method(..) | Table { .. }
      ) && matches!(fields(site.word), (Op::Len, dst, src, ..) if dst == target && src == base) =>
    {
      (operand, Unary(UnaryOp::Length, Box::new(Reg(base))))
    }
    _ => return None,
  };
  Some(Materialization {
    slot: base,
    initializer,
    result,
    local: true,
  })
}

// A field result written below its prepared receiver before this comparison
// can belong to an existing local.
pub(super) fn stored_field_slot(
  value: &Expr,
  code: &[Word],
  setup: &std::ops::Range<usize>,
) -> Option<usize> {
  if setup.len() < 2 {
    return None;
  }
  let test = setup.end;
  let Expr::Field(receiver, key) = value else {
    return None;
  };
  if !matches!(
    receiver.as_ref(),
    Expr::Up(_) | Expr::Global(_) | Expr::Field(..) | Expr::Call(..) | Expr::Method(..)
  ) {
    return None;
  }
  let words = code.get(test - 2..test + 2)?;
  let (_, base, ..) = fields(words[0]);
  let (_, dst, ..) = fields(words[1]);
  let (predicate, _, b, c, _) = fields(words[2]);
  (dst < base
    && receiver_write(words[0], base, receiver)
    && field_read(words[1], dst, base, key)
    && predicate.is_comparison()
    && (dst == b || dst == c)
    && words[3].op == Op::Jmp)
    .then_some(dst)
}
