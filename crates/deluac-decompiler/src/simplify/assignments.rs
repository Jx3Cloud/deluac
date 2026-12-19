//! Recover assignments and preserve the order of staged operands and stores.

use super::allocation::{following_call_at, guard_call_at};
use super::{live_in, reads, simplify, Simplification};
use crate::func::Constant;
use crate::ir::ReturnSite;
use crate::ir::{Expr, LocalScopeEnd, Stmt};
use crate::pass::Plan;
use crate::registers::{range, slot as bit, Registers as Live};
use crate::source::OptimizationLevel;
use std::collections::HashSet;
use Expr::*;

pub(super) struct RecoveredAssignment {
  pub start: usize,
  pub statement: Stmt,
  pub call_result_base: Option<usize>,
}

pub(super) struct PlanStagedAssignment<'settings, 'constants> {
  pub live_in: Live,
  pub following_call_base: Option<usize>,
  pub settings: &'settings Simplification<'constants>,
}

impl Plan<(&[Stmt], &[(Stmt, Live)])> for PlanStagedAssignment<'_, '_> {
  type Output = Option<RecoveredAssignment>;

  fn plan(&self, (prefix, suffix): (&[Stmt], &[(Stmt, Live)])) -> Self::Output {
    let Self {
      live_in: live,
      following_call_base,
      settings,
    } = *self;
    let assignment = stored_result_fields(prefix, live | settings.cells)
      .or_else(|| staged_nil_pair(prefix, live | settings.cells))
      .or_else(|| staged_indexed_assignment(prefix, suffix, live, settings))
      .or_else(|| staged_result_assignment(prefix, suffix, live, settings))
      .or_else(|| staged_assignment(prefix, live, settings.optimization));
    if let Some((start, statement)) = assignment {
      return Some(RecoveredAssignment {
        start,
        statement,
        call_result_base: None,
      });
    }
    if let Some((start, statement, base)) =
      staged_field_assignment(prefix, suffix, live, settings, following_call_base, false)
    {
      return Some(RecoveredAssignment {
        start,
        statement,
        call_result_base: Some(base),
      });
    }
    staged_local_field_pair(prefix, suffix, live, settings.cells).map(|(start, statement)| {
      RecoveredAssignment {
        start,
        statement,
        call_result_base: None,
      }
    })
  }
}

pub(super) fn recover_final_field_assignment(
  body: &mut Vec<Stmt>,
  exit: Live,
  on_break: Live,
  pins: Live,
  settings: &Simplification<'_>,
) {
  // The earlier sweep keeps call slots visible to neighbouring assignments.
  // A final store can use them after the other rewrites have converged.
  let (end, live) = match body.last() {
    Some(ret @ Stmt::Return { values, .. }) if values.is_empty() => {
      (body.len() - 1, live_in(ret, exit, on_break))
    }
    _ => (body.len(), exit),
  };
  if let Some((start, assignment, _)) =
    staged_field_assignment(&body[..end], &[], live | pins, settings, None, true)
  {
    body.splice(start..end, [assignment]);
  }
}

// Lua creates the closure before SETTABLE reads the receiver and key.
// A literal key or a local key below the closure's result can still use
// that ordering. An explicit cell or computed operand needs its own read.
pub(super) fn store_field_function(
  stmt: &mut Stmt,
  temp: usize,
  value: &Expr,
  cells: Live,
) -> bool {
  let Stmt::Set(dst, src) = stmt else {
    return false;
  };
  let ([Field(table, key)], [Reg(r)]) = (dst.as_slice(), src.as_slice()) else {
    return false;
  };
  let direct_key = match key.as_ref() {
    K(_) => true,
    Reg(slot) | RetainedLocal(slot) => *slot < temp && !cells.contains(*slot),
    _ => false,
  };
  if *r != temp
    || !matches!(value, Closure { .. })
    || !direct_key
    || !matches!(table.as_ref(), Reg(owner) if *owner != temp && !cells.contains(*owner))
  {
    return false;
  }
  src[0] = value.clone();
  true
}

pub(super) fn copied_results(stmt: &Stmt, base: usize, count: usize) -> Option<&[Expr]> {
  let Stmt::Set(results, values) = stmt else {
    return None;
  };
  (results.len() == count
    && results
      .iter()
      .enumerate()
      .all(|(i, result)| matches!(result, Reg(slot) if *slot == base + i))
    && matches!(values.as_slice(), [Call(..) | Method(..) | Varargs]))
  .then_some(values)
}

pub(super) fn is_staged_result(body: &[Stmt], result: usize, roundtrip: bool) -> bool {
  // Lua copies the highest result first. The producer of an unread lower
  // result can sit before several other copies from the same assignment.
  let producer = body.iter().rev().enumerate().find(|(offset, stmt)| {
    !roundtrip
      || !matches!(stmt, Stmt::Set(to, from) if matches!((to.as_slice(), from.as_slice()),
        ([Reg(dst)], [Reg(src)]) if *dst < result && *src == result + offset + 1))
  });
  matches!(producer, Some((_, Stmt::Set(to, from)))
    if (to.len() == 1 || roundtrip)
      && (matches!(from.as_slice(), [Call(..) | Method(..)])
        || roundtrip && matches!(from.as_slice(), [Varargs]))
      && to.iter().any(|target| matches!(target, Reg(slot) if *slot == result)))
}

// Lua evaluates parallel assignment values from left to right and copies
// them to their destinations from right to left. Recover that assignment
// once each temporary is independent of the other values and dead afterward.
fn staged_assignment(
  body: &[Stmt],
  live: Live,
  optimization: OptimizationLevel,
) -> Option<(usize, Stmt)> {
  fn assignment(stmt: &Stmt) -> Option<(usize, &Expr, &Expr)> {
    let (target @ (Reg(dst) | RetainedLocal(dst)), value) = single_store(stmt)? else {
      return None;
    };
    Some((*dst, target, value))
  }
  let (first_dst, _, Reg(base)) = assignment(body.last()?)? else {
    return None;
  };
  if first_dst >= *base || live.contains(*base) {
    return None;
  }
  let mut targets = Vec::new();
  let mut assigned = Live::EMPTY;
  for stmt in body.iter().rev() {
    let Some((dst, target, Reg(src))) = assignment(stmt) else {
      break;
    };
    if dst >= *base || assigned.contains(dst) || *src != *base + targets.len() {
      break;
    }
    assigned |= bit(dst);
    targets.push(target.clone());
  }
  let copied = targets.len();
  let temps = crate::registers::range(*base, *base + copied);
  if live & temps != Live::EMPTY {
    return None;
  }
  let before_copies = &body[..body.len() - copied];
  if copied > 1 {
    if let Some((start, values)) = staged_nil_padding(before_copies, *base, copied, temps) {
      return Some((start, Stmt::assign(targets, values)));
    }
  }
  let staged_values = |statements: &[Stmt]| {
    statements
      .iter()
      .enumerate()
      .map(|(i, stmt)| {
        let (dst, _, value) = assignment(stmt)?;
        (dst == *base + i && value.reads() & temps == Live::EMPTY).then(|| value.clone())
      })
      .collect::<Option<Vec<Expr>>>()
  };
  let start = before_copies.len().checked_sub(copied)?;
  if copied > 1 {
    if let Some(mut values) = staged_values(&before_copies[start..]) {
      // Lua omits a final self-copy. If the next local was just
      // assigned, restoring that unchanged operand keeps the preceding
      // choice in its own slot instead of generating TESTSET.
      if optimization == OptimizationLevel::Roundtrip
        && matches!(values.last(), Some(Binary("or" | "and", ..)))
      {
        if let (Some(Reg(last)), Some((Reg(held), _))) =
          (targets.last(), body[..start].last().and_then(single_store))
        {
          if last + 1 == *held && held < base && !assigned.contains(*held) {
            targets.push(RetainedLocal(*held));
            values.push(RetainedLocal(*held));
            return Some((start, Stmt::assign(targets, values)));
          }
        }
      }
      if optimization == OptimizationLevel::Roundtrip
        && matches!(values.last(), Some(Reg(_) | RetainedLocal(_)))
        && values
          .iter()
          .all(|value| matches!(value, Reg(_) | RetainedLocal(_) | Nil))
      {
        return Some((start, scoped_copies(*base, targets, values)));
      }
      return Some((start, Stmt::assign(targets, values)));
    }
  }
  // The preceding pass may already have inlined the last value into its
  // destination, leaving only the copies of the earlier staged results.
  let (last, earlier) = before_copies.split_last()?;
  let (dst, target, value) = assignment(last)?;
  if dst >= *base || assigned.contains(dst) || value.reads() & temps != Live::EMPTY {
    return None;
  }
  let start = start.checked_sub(1)?;
  let mut values = staged_values(&earlier[start..])?;
  targets.push(target.clone());
  values.push(value.clone());
  Some((start, Stmt::assign(targets, values)))
}

// A parallel assignment would write the final local directly. Staging
// the copies in a local scope preserves the original moves and store order.
fn scoped_copies(base: usize, targets: Vec<Expr>, values: Vec<Expr>) -> Stmt {
  let end = base + targets.len();
  let registers = base..end;
  let mut statements = vec![Stmt::assign(registers.clone().map(Reg).collect(), values)];
  statements.extend(
    targets
      .into_iter()
      .zip(registers)
      .rev()
      .map(|(target, source)| {
        let target = if let Reg(slot) = target {
          RetainedLocal(slot)
        } else {
          target
        };
        Stmt::assign(vec![target], vec![Reg(source)])
      }),
  );
  Stmt::Locals(range(base, end), statements, LocalScopeEnd::BeforeReuse)
}

// For 'a, b = nil, nil' Lua can clear b directly. When b is
// the top local, the nil staged for a shares the LOADNIL.
fn staged_nil_pair(body: &[Stmt], live: Live) -> Option<(usize, Stmt)> {
  let [.., Stmt::Set(to, values), store] = body else {
    return None;
  };
  let ([Reg(last), Reg(temp)], [Nil]) = (to.as_slice(), values.as_slice()) else {
    return None;
  };
  let (target, Reg(r)) = single_store(store)? else {
    return None;
  };
  if !to.attributes.is_empty()
    || !matches!(store, Stmt::Set(targets, _) if targets.attributes.is_empty())
    || *temp != last + 1
    || r != temp
    || live.contains(*temp)
  {
    return None;
  }
  let target = match target {
    Reg(slot) if *slot < *last => RetainedLocal(*slot),
    Field(t, k)
      if matches!(t.as_ref(), Reg(slot) | RetainedLocal(slot) if slot < last)
        && matches!(k.as_ref(), K(_) | Reg(_) | RetainedLocal(_))
        && k.reads() & !Live::below(*last) == Live::EMPTY =>
    {
      target.clone()
    }
    _ => return None,
  };
  Some((
    body.len() - 2,
    Stmt::assign(vec![target, RetainedLocal(*last)], vec![Nil, Nil]),
  ))
}

fn staged_nil_padding(
  producers: &[Stmt],
  base: usize,
  count: usize,
  frame: Live,
) -> Option<(usize, Vec<Expr>)> {
  let Stmt::Set(_, final_values) = producers.last()? else {
    return None;
  };
  if !matches!(final_values.as_slice(), [Nil])
    && !matches!(final_values.as_slice(), [RetainedInitializer(value)] if matches!(value.as_ref(), Nil))
  {
    return None;
  }
  let (start, mut values) = staged_assignment_values(producers, base, count, false, None)?;
  if reads(&values) & frame != Live::EMPTY {
    return None;
  }
  use_assignment_padding(&mut values, count);
  Some((start, values))
}

// Lua can pass the final nil as an RK operand. The remaining nils
// share a LOADNIL and are copied in reverse order. Recovering the
// entire assignment preserves the order of the upvalue references.
fn staged_field_clear(
  prefix: &[Stmt],
  base: usize,
  targets: &[Expr],
  settings: &Simplification<'_>,
) -> Option<Expr> {
  let [.., Stmt::Set(slots, init), last] = prefix else {
    return None;
  };
  let (target @ Field(table, key), K(index)) = single_store(last)? else {
    return None;
  };
  if !matches!(settings.constants.get(*index), Some(Constant::Nil))
    || !matches!(init.as_slice(), [Nil])
    || !slots.attributes.is_empty()
    || slots.len() != targets.len()
    || !slots
      .iter()
      .enumerate()
      .all(|(i, t)| matches!(t, Reg(r) if *r == base + i))
    || !super::allocation::lower_rk(key, base, settings.cells)
    || !matches!(table.as_ref(), TableUpvalue(_))
    || !targets
      .iter()
      .all(|t| matches!(t, Field(table, _) if matches!(table.as_ref(), TableUpvalue(_))))
  {
    return None;
  }
  Some(target.clone())
}

// Lua stores call results from right to left. Repeated destinations
// still receive every copy. An indexed target can also use a register
// directly, provided the earlier stores cannot change its table or key.
fn staged_result_assignment(
  body: &[Stmt],
  following: &[(Stmt, Live)],
  live: Live,
  settings: &Simplification<'_>,
) -> Option<(usize, Stmt)> {
  let cells = settings.cells;
  let (_, Reg(base)) = single_store(body.last()?)? else {
    return None;
  };
  let base = *base;
  let mut targets = Vec::new();
  let mut indexed = Live::EMPTY;
  let mut tables = Live::EMPTY;
  for stmt in body.iter().rev() {
    let Some((target, Reg(value))) = single_store(stmt) else {
      break;
    };
    if *value != base + targets.len() {
      break;
    }
    match target {
      Global(_) => {}
      Up(index) if !tables.contains(*index) => {}
      Field(table, key) if super::allocation::lower_rk(key, base, cells) => {
        match table.as_ref() {
          Reg(index) | RetainedLocal(index) if *index < base && !cells.contains(*index) => {}
          TableUpvalue(index) => tables |= bit(*index),
          _ => break,
        }
        indexed |= target.reads();
      }
      Reg(slot) | RetainedLocal(slot) if *slot < base && !indexed.contains(*slot) => {}
      _ => break,
    }
    targets.push(target.clone());
  }
  let count = targets.len();
  if tables != Live::EMPTY && (live | cells) & range(base, base + count) == Live::EMPTY {
    let prefix = &body[..body.len() - count];
    if let Some(last) = staged_field_clear(prefix, base, &targets, settings) {
      targets.push(last);
      return Some((
        prefix.len() - 2,
        Stmt::assign(targets, vec![Nil; count + 1]),
      ));
    }
  }
  // A call that starts above every result still reserves those slots,
  // even if the individual stores consume their final reads.
  if count < 2
    // With only local receivers the result slots can be locals too.
    // Upvalue table stores also carry the key ordering checked below.
    || tables == Live::EMPTY && targets.iter().all(|t| matches!(t, Field(..)))
    || following_call_at(following, base + count)
  {
    return None;
  }
  let producer = body.len().checked_sub(count + 1)?;
  let values = copied_results(&body[producer], base, count)?;
  if (live | reads(values)) & range(base, base + count) != Live::EMPTY {
    return None;
  }
  // The compiler interns assignment keys before the callee and arguments.
  // A new key interned after the call belongs to a separate store.
  if targets.iter().any(|t| matches!(t, Field(..)))
    && !assignment_constants_in_order(
      &body[..producer],
      &targets,
      values,
      settings.constants,
      |_| false,
    )
  {
    return None;
  }
  Some((producer, Stmt::assign(targets, values.to_vec())))
}

// With local receivers, Lua can stage the first value and write the second
// directly. The next expression must reuse the staging slot to establish
// where the temporary ends.
fn staged_local_field_pair(
  body: &[Stmt],
  following: &[(Stmt, Live)],
  live: Live,
  cells: Live,
) -> Option<(usize, Stmt)> {
  let [.., Stmt::Set(temporary, staged), Stmt::Set(right, right_value), Stmt::Set(left, left_value)] =
    body
  else {
    return None;
  };
  let ([Reg(slot)], [first]) = (temporary.as_slice(), staged.as_slice()) else {
    return None;
  };
  let ([Reg(result)], [last]) = (left_value.as_slice(), right_value.as_slice()) else {
    return None;
  };
  let ([left @ Field(left_table, left_key)], [right @ Field(right_table, right_key)]) =
    (left.as_slice(), right.as_slice())
  else {
    return None;
  };
  let (Reg(left_slot), K(left_index), Reg(right_slot), K(right_index)) = (
    left_table.as_ref(),
    left_key.as_ref(),
    right_table.as_ref(),
    right_key.as_ref(),
  ) else {
    return None;
  };
  let reuses_slot = match (first, following.last()) {
    (Nil, Some((Stmt::Each(.., frame), _))) => frame.base == *slot,
    // A call returning into this slot declares a new local here. A call
    // with no result leaves the lifetime of a later write ambiguous.
    (Nil, Some((Stmt::Set(_, from), _))) => {
      matches!(from.as_slice(), [Call(_, _, base) | Method(_, _, _, base)] if base == slot)
        && following_call_at(following, *slot)
    }
    (Reg(r) | RetainedLocal(r), next) if r < slot => {
      following_call_at(following, *slot)
        || matches!(next, Some((Stmt::If(test, ..), _)) if guard_call_at(test, *slot))
    }
    _ => false,
  };
  if result != slot
    || left_slot >= slot
    || right_slot >= slot
    || left_index >= right_index
    || cells.contains(*left_slot)
    || cells.contains(*right_slot)
    || live.contains(*slot)
    || !reuses_slot
    || !matches!(last, K(_)) && !matches!(last, Reg(r) | RetainedLocal(r) if r < slot)
  {
    return None;
  }
  Some((
    body.len() - 3,
    Stmt::assign(
      vec![left.clone(), right.clone()],
      vec![first.clone(), last.clone()],
    ),
  ))
}

// The last call can supply all the results or follow scalar values that
// already occupy the first result slots.
fn staged_call_values(body: &[Stmt], base: usize, count: usize) -> Option<(usize, Vec<Expr>)> {
  let (last, before) = body.split_last()?;
  let Stmt::Set(results, _) = last else {
    return None;
  };
  let prefix = count.checked_sub(results.len())?;
  let start = before.len().checked_sub(prefix)?;
  let tail = copied_results(last, base + prefix, results.len())?;
  let mut values = Vec::with_capacity(prefix + tail.len());
  for (offset, stmt) in before[start..].iter().enumerate() {
    let Stmt::Set(to, from) = stmt else {
      return None;
    };
    let ([Reg(slot)], [value @ (Reg(_) | RetainedLocal(_) | K(_) | Nil | Bool(_))]) =
      (to.as_slice(), from.as_slice())
    else {
      return None;
    };
    if *slot != base + offset {
      return None;
    }
    values.push(value.clone());
  }
  values.extend_from_slice(tail);
  Some((start, values))
}

pub(super) fn single_store(stmt: &Stmt) -> Option<(&Expr, &Expr)> {
  let Stmt::Set(to, from) = stmt else {
    return None;
  };
  let ([target], [value]) = (to.as_slice(), from.as_slice()) else {
    return None;
  };
  Some((target, value))
}

fn index_operands(target: &mut Expr) -> impl Iterator<Item = &mut Expr> {
  match target {
    Field(table, key) => [Some(table.as_mut()), Some(key.as_mut())],
    _ => [None, None],
  }
  .into_iter()
  .flatten()
}

// Replay the assignment's LHS preparation in source order. An indexed
// operand evaluates into the next temporary. Assigning to a local can
// instead save it for any earlier indexed destination that uses it.
fn prepared_assignment_targets(
  targets: &[&Expr],
  producers: &[&Expr],
  base: usize,
  cells: Live,
) -> Option<Vec<Expr>> {
  let first = base - producers.len();
  let temporaries = range(first, base);
  let mut next = first;
  let mut targets: Vec<_> = targets.iter().map(|target| (*target).clone()).collect();
  for index in 0..targets.len() {
    let (previous, current) = targets.split_at_mut(index);
    let target = &mut current[0];
    if let Reg(dst) = target {
      if *dst >= first || cells.contains(*dst) {
        return None;
      }
      let saved = producers.get(next - first);
      let mut used = false;
      for operand in previous.iter_mut().flat_map(index_operands) {
        if matches!(operand, Reg(local) | RetainedLocal(local) if local == dst) {
          return None;
        }
        // Only a temporary can be the saved copy for this conflict.
        // A receiver or key retained by a later frame is a local.
        if matches!(operand, Reg(slot) if *slot == next)
          && matches!(saved, Some(Reg(local) | RetainedLocal(local)) if local == dst)
        {
          // Retain the binding that the compiler copied for this conflict.
          *operand = RetainedLocal(*dst);
          used = true;
        }
      }
      next += usize::from(used);
    } else {
      for operand in index_operands(target) {
        let (Reg(slot) | RetainedLocal(slot)) = operand else {
          continue;
        };
        if !temporaries.contains(*slot) {
          continue;
        }
        let producer = producers[*slot - first];
        if matches!(producer, Reg(_) | RetainedLocal(_)) {
          continue;
        }
        if *slot != next || producer.reads() & (temporaries | cells) != Live::EMPTY {
          return None;
        }
        *operand = producer.clone();
        next += 1;
      }
    }
  }
  (next == base && reads(&targets) & (temporaries | cells) == Live::EMPTY).then_some(targets)
}

// Moving indexed operands into the left-hand side can change when Lua
// interns their constants. Keep the order of their first appearances.
pub(crate) fn assignment_constants_in_order(
  prefix: &[Stmt],
  targets: &[Expr],
  values: &[Expr],
  constants: &[Constant],
  already_interned: impl Fn(usize) -> bool,
) -> bool {
  fn visit(expr: &Expr, constants: &[Constant], check: &mut impl FnMut(usize) -> bool) -> bool {
    match expr {
      // Synthetic immediate operands do not intern a pool entry.
      K(index) | Global(index) => *index >= constants.len() || check(*index),
      Field(table, key) | Binary(_, table, key, _) => {
        visit(table, constants, check) && visit(key, constants, check)
      }
      Call(f, args, _) => {
        visit(f, constants, check) && args.iter().all(|arg| visit(arg, constants, check))
      }
      Method(receiver, name, args, _) => {
        visit(receiver, constants, check)
          && constants
            .iter()
            .position(|constant| {
              constant.as_string().and_then(crate::dialect::constant_text) == Some(name.as_str())
            })
            .is_some_and(&mut *check)
          && args.iter().all(|arg| visit(arg, constants, check))
      }
      Unary(_, operand) | Spread(operand) | SingleResult(operand) => {
        visit(operand, constants, check)
      }
      Table { fields, .. } => fields.iter().all(|(key, value)| {
        key.as_ref().is_none_or(|key| visit(key, constants, check))
          && visit(value, constants, check)
      }),
      _ => true,
    }
  }
  // Constant indices are allocated in order. Any index below the
  // highest one in a preceding statement has already been interned,
  // possibly in an outer scope that is absent from this block.
  let mut prior = 0;
  for stmt in prefix {
    let mut note = |index| {
      prior = prior.max(index + 1);
      true
    };
    match stmt {
      Stmt::Set(lhs, rhs) => {
        for expr in lhs.iter().chain(rhs) {
          visit(expr, constants, &mut note);
        }
      }
      Stmt::Call { expression, .. } => {
        visit(expression, constants, &mut note);
      }
      _ => {}
    }
  }
  let mut seen = HashSet::new();
  let mut last = None;
  targets.iter().chain(values).all(|expr| {
    visit(expr, constants, &mut |index| {
      if index < prior || already_interned(index) || !seen.insert(index) {
        return true;
      }
      let ordered = last.is_none_or(|last| last < index);
      last = Some(index);
      ordered
    })
  })
}

// Decode the result slots before their stores are simplified separately.
// Each expression can supply one value, a final call's results, or nil padding.
fn staged_assignment_values(
  body: &[Stmt],
  base: usize,
  count: usize,
  at_entry: bool,
  last_staged_target: Option<&Expr>,
) -> Option<(usize, Vec<Expr>)> {
  let mut remaining = count;
  let mut values = Vec::with_capacity(count);
  let mut has_arity_adjustment = false;
  for (index, stmt) in body.iter().enumerate().rev() {
    let Stmt::Set(to, from) = stmt else {
      return None;
    };
    let [value] = from.as_slice() else {
      return None;
    };
    let value = if let RetainedInitializer(literal) = value {
      literal.as_ref()
    } else {
      value
    };
    let unfilled = remaining.checked_sub(to.len())?;
    let start = base + unfilled;
    if to.is_empty()
      || !to
        .iter()
        .enumerate()
        .all(|(i, dest)| matches!(dest, Reg(r) if *r == start + i))
    {
      return None;
    }
    match value {
      Nil => {
        has_arity_adjustment = true;
        values.extend(std::iter::repeat_n(Nil, to.len()));
      }
      Call(..) | Method(..) | Varargs => {
        has_arity_adjustment = true;
        if to.len() == 1 {
          values.push(value.clone());
        } else if remaining == count {
          values.push(Spread(Box::new(value.clone())));
        } else {
          return None;
        }
      }
      Spread(_) => return None,
      _ if to.len() == 1 => values.push(value.clone()),
      _ => return None,
    }
    remaining = unfilled;
    if remaining == 0 {
      // Lua stages every earlier RHS in a register, but stores the last
      // scalar directly when the target accepts its expression form.
      let scalar_uses_slot = match last_staged_target {
        None => true,
        Some(target @ (Field(..) | Global(_) | Up(_))) => match values.first() {
          Some(Field(..) | Global(_) | Up(_) | Table { .. } | Unary(..) | Binary("..", ..)) => true,
          // Comparisons materialize a boolean in the operand frame.
          Some(Binary("==" | "~=" | "<" | "<=" | ">" | ">=", ..)) => true,
          Some(Binary(op, left, right, _)) if crate::bytecode::Arithmetic::opcode(op).is_some() => {
            !matches!((&**left, &**right), (K(_), K(_)))
          }
          // A runtime choice joins in a register even when its fallback
          // is a literal that would fit directly in SETTABLE on its own.
          Some(Binary("and" | "or", left, ..)) => !matches!(&**left, K(_) | Nil | Bool(_)),
          Some(K(index)) => *index >= 256 || !matches!(target, Field(..)),
          Some(Bool(_)) => !matches!(target, Field(..)),
          _ => false,
        },
        _ => false,
      };
      values.reverse();
      return (has_arity_adjustment || scalar_uses_slot).then_some((index, values));
    }
  }
  // The compiler omits nil initialization at instruction zero when
  // the destination is a fresh stack slot.
  if !at_entry {
    return None;
  }
  values.extend(std::iter::repeat_n(Nil, remaining));
  values.reverse();
  Some((0, values))
}

pub(super) fn assignment_setup_start(body: &[Stmt], base: usize) -> usize {
  operand_setup_start(body, base, false)
}

// Constructor fields can be part of the right hand side. When
// collecting assignment targets, a store ends the preceding statement.
fn operand_setup_start(body: &[Stmt], base: usize, allow_records: bool) -> usize {
  body
    .iter()
    .rposition(|stmt| match stmt {
      Stmt::Set(to, _) => !to.iter().all(|target| match target {
        Reg(reg) => *reg >= base,
        Field(table, _) if allow_records => matches!(table.as_ref(), Reg(reg) if *reg >= base),
        _ => false,
      }),
      Stmt::List(table, ..) => *table < base,
      _ => true,
    })
    .map_or(0, |index| index + 1)
}

// A split LOADNIL leaves the lower part as a retained initializer.
// A lone LOADNIL can instead be a field value that did not fit in RK.
fn follows_clear(prefix: &[Stmt], base: usize) -> bool {
  let Some(Stmt::Set(lower, values)) = prefix.last() else {
    return false;
  };
  matches!(lower.last(), Some(Reg(last)) if last + 1 == base)
    && matches!(values.as_slice(), [RetainedInitializer(value)] if matches!(**value, Nil))
}

// A discarded nil immediately below a saved address belongs to the
// previous statement. The copy needs the same slot for the key.
fn address_setup_start(body: &[Stmt], base: usize) -> usize {
  let start = assignment_setup_start(body, base);
  let [clear, saved, ..] = &body[start..] else {
    return start;
  };
  match (single_store(clear), single_store(saved)) {
    (Some((Reg(dst), Nil)), Some((Reg(copy), Reg(old) | RetainedLocal(old))))
      if *dst == base && dst == copy && old < dst =>
    {
      start + 1
    }
    _ => start,
  }
}

fn simplify_assignment_setup(
  body: &[Stmt],
  base: usize,
  outputs: Live,
  final_value: Option<(usize, &Expr)>,
  captured: Live,
  constants: &[Constant],
) -> Vec<Stmt> {
  let mut setup: Vec<_> = body
    .iter()
    .map(|stmt| match stmt {
      Stmt::Set(to, from) => Stmt::Set(to.clone(), from.clone()),
      Stmt::List(table, offset, values) => Stmt::List(*table, *offset, values.clone()),
      _ => unreachable!(),
    })
    .collect();
  if let Some((slot, value)) = final_value {
    setup.push(Stmt::assign(vec![Reg(slot)], vec![value.clone()]));
  }
  if !setup.is_empty() {
    let settings = Simplification::new(
      constants,
      Live::EMPTY,
      Live::below(base),
      OptimizationLevel::Roundtrip,
    );
    simplify(&mut setup, outputs, Live::EMPTY, captured, &settings);
  }
  setup
}

fn assignment_setup_writes(setup: &[Stmt]) -> Live {
  setup.iter().fold(Live::EMPTY, |slots, stmt| {
    slots
      | match stmt {
        Stmt::Set(to, _) => reads(to),
        Stmt::List(table, ..) => bit(*table),
        _ => unreachable!(),
      }
  })
}

struct PlanDirectOperand<'a> {
  base: usize,
  may_omit_initial_nil: bool,
  staged_count: usize,
  live: Live,
  captured: Live,
  constants: &'a [Constant],
}

impl Plan<(&[Stmt], &Expr)> for PlanDirectOperand<'_> {
  type Output = Option<(usize, Vec<Expr>)>;

  fn plan(&self, (body, value): (&[Stmt], &Expr)) -> Self::Output {
    let start = assignment_setup_start(body, self.base);
    let setup = &body[start..];
    let output = self.base + self.staged_count;
    let writes = assignment_setup_writes(setup) | bit(output);
    if writes & (self.live | self.captured) != Live::EMPTY || value.reads() & writes == Live::EMPTY
    {
      return None;
    }
    // The last RHS writes directly to its target. Give the setup
    // simplifier a temporary output so it can fold that value's
    // producers while keeping the other RHS values available.
    let normalized = simplify_assignment_setup(
      setup,
      self.base,
      range(self.base, output + 1),
      Some((output, value)),
      self.captured,
      self.constants,
    );
    let (0, values) = staged_assignment_values(
      &normalized,
      self.base,
      self.staged_count + 1,
      self.may_omit_initial_nil && start == 0,
      None,
    )?
    else {
      return None;
    };
    (reads(&values) & writes == Live::EMPTY).then_some((start, values))
  }
}

fn valid_staged_target(target: &Expr, base: usize, first_temporary: usize) -> bool {
  match target {
    Reg(dst) => *dst < first_temporary,
    Field(..) => target.reads() & !Live::below(base) == Live::EMPTY,
    Global(_) | Up(_) => true,
    _ => false,
  }
}

fn staged_store_targets(
  body: &[Stmt],
  base: usize,
  first_temporary: usize,
  include_retained: bool,
) -> Vec<&Expr> {
  let mut targets = Vec::new();
  for stmt in body.iter().rev() {
    let Some((target, value)) = single_store(stmt) else {
      break;
    };
    let source = match value {
      Reg(slot) => *slot,
      RetainedLocal(slot) if include_retained => *slot,
      _ => break,
    };
    if source != base + targets.len() || !valid_staged_target(target, base, first_temporary) {
      break;
    }
    targets.push(target);
  }
  targets
}

pub(crate) fn retained_staged_stores(
  body: &[Stmt],
  following_base: usize,
) -> Option<(usize, usize)> {
  let (_, Reg(base)) = single_store(body.last()?)? else {
    return None;
  };
  let base = *base;
  if following_base <= base {
    return None;
  }
  let count = staged_store_targets(body, base, base, false).len();
  if count < 2 || following_base != base + count {
    return None;
  }
  // All store operands remain below the next allocation. Their values
  // may be dead even though their local declarations still occupy slots.
  let stores = body.len() - count;
  let (start, values) = staged_assignment_values(&body[..stores], base, count, false, None)?;
  (reads(&values) & range(base, following_base) == Live::EMPTY).then_some((start, stores))
}

// Lua evaluates surplus expressions before the stores. Retain their
// slots when a complete run of scalar producers extends past the last
// staged result and none of the extra values can be observed afterward.
fn surplus_assignment_values(
  body: &[Stmt],
  base: usize,
  count: usize,
  first_temporary: usize,
  occupied: Live,
  constants: &[Constant],
) -> Option<(usize, Vec<Expr>)> {
  // Surplus expressions still run before the stores. An unparenthesized
  // call in the final position requests zero results and has no Set.
  let (producers, final_call, end) = match body.split_last()? {
    (Stmt::Set(targets, _), _) => {
      let Reg(last) = targets.last()? else {
        return None;
      };
      (body, None, last + 1)
    }
    (
      Stmt::Call {
        base: slot,
        expression,
      },
      prefix,
    ) => (prefix, Some((*slot, expression)), slot + 1),
    _ => return None,
  };
  if count == 0 || end <= base + count || occupied & range(base + count, end) != Live::EMPTY {
    return None;
  }
  let (start, mut values) =
    staged_assignment_values(body, base, end - base, false, None).or_else(|| {
      let start = operand_setup_start(producers, base, true);
      let setup = &producers[start..];
      if setup.is_empty() || assignment_setup_writes(setup) & occupied != Live::EMPTY {
        return None;
      }
      let normalized = simplify_assignment_setup(
        setup,
        base,
        range(base, end),
        final_call,
        occupied,
        constants,
      );
      let (0, values) = staged_assignment_values(&normalized, base, end - base, false, None)?
      else {
        return None;
      };
      Some((start, values))
    })?;
  if values.len() != end - base
    || reads(&values) & !Live::below(first_temporary) != Live::EMPTY
    || !values[count..].iter().all(|expr| {
      matches!(
        expr,
        Nil
          | Reg(_)
          | RetainedLocal(_)
          | K(_)
          | Bool(_)
          | Call(..)
          | Method(..)
          | Field(..)
          | Up(_)
          | Global(_)
      )
    })
  {
    return None;
  }
  if final_call.is_none() {
    if let Some(last @ (Call(..) | Method(..))) = values.last_mut() {
      *last = SingleResult(Box::new(std::mem::replace(last, Nil)));
    }
  }
  Some((start, values))
}

pub(crate) struct ParallelAssignment {
  pub start: usize,
  pub first_temporary: usize,
  pub statement: Stmt,
  pub omitted_target: bool,
}

// The receiver's future slot is free during key evaluation. Lua can
// use it for the left operand, writing the result above that slot just
// before loading the table. Require both operands in evaluation order.
fn computed_upvalue_key(setup: &[Stmt], table: usize, index: usize) -> Option<(usize, Expr)> {
  let (last, prefix) = setup.split_last()?;
  let (Reg(dst), value) = single_store(last)? else {
    return None;
  };
  if *dst != index {
    return None;
  }
  if let Up(_) = value {
    return Some((prefix.len(), value.clone()));
  }
  let Binary(op, left, right, None) = value else {
    return None;
  };
  crate::bytecode::Arithmetic::opcode(op)?;
  if !matches!((&**left,&**right),(Reg(l)|RetainedLocal(l),Reg(r)|RetainedLocal(r)) if *l==table && *r==index)
  {
    return None;
  }
  let [earlier @ .., lhs, rhs] = prefix else {
    return None;
  };
  let (Reg(a), x @ Up(_)) = single_store(lhs)? else {
    return None;
  };
  let (Reg(b), y @ Up(_)) = single_store(rhs)? else {
    return None;
  };
  (*a == table && *b == index).then(|| (earlier.len(), crate::ir::binary(op, x.clone(), y.clone())))
}

// Lua 5.4+ reads an upvalue receiver after its computed key. The
// key occupies the next higher slot even though its instruction came
// first. Recover the address frame in source order, including the case
// of a local key that needed no preparation. Lua 5.2 and 5.3 store
// through the upvalue directly, reserving only the key.
fn upvalue_addresses(
  setup: &[Stmt],
  targets: &[&Expr],
  base: usize,
  occupied: Live,
  computed_upvalue_keys: bool,
) -> Option<(usize, usize, Vec<Expr>)> {
  let mut next = base;
  let mut at = setup.len();
  let mut result = Vec::with_capacity(targets.len());
  for target in targets.iter().rev() {
    if matches!(target, Up(_)) {
      result.push((*target).clone());
      continue;
    }
    let Field(receiver, key) = target else {
      return None;
    };
    if !computed_upvalue_keys {
      let (Reg(index) | RetainedLocal(index)) = key.as_ref() else {
        return None;
      };
      let TableUpvalue(up) = receiver.as_ref() else {
        return None;
      };
      at = at.checked_sub(1)?;
      let (Reg(dst), value @ Up(_)) = single_store(&setup[at])? else {
        return None;
      };
      if *index + 1 != next || dst != index {
        return None;
      }
      result.push(Field(Box::new(TableUpvalue(*up)), Box::new(value.clone())));
      next = *index;
      continue;
    }
    let Reg(table) = receiver.as_ref() else {
      return None;
    };
    at = at.checked_sub(1)?;
    let (Reg(slot), Up(up) | TableUpvalue(up)) = single_store(&setup[at])? else {
      return None;
    };
    if slot != table {
      return None;
    }
    let key = match key.as_ref() {
      // A conflicting upvalue assignment saves the receiver even
      // when the key is a constant that would fit in SETTABUP.
      K(index) if next == *table + 1 && result.contains(&Up(*up)) => K(*index),
      Reg(index) | RetainedLocal(index) if *index == *table + 1 && next == *index + 1 => {
        let (start, value) = computed_upvalue_key(&setup[..at], *table, *index)?;
        at = start;
        value
      }
      Reg(index) | RetainedLocal(index) if next == *table + 1 && index < table => {
        RetainedLocal(*index)
      }
      _ => return None,
    };
    result.push(Field(Box::new(TableUpvalue(*up)), Box::new(key)));
    next = *table;
  }
  if next == base || (occupied | reads(&result)) & range(next, base) != Live::EMPTY {
    return None;
  }
  result.reverse();
  Some((at, next, result))
}

pub(crate) fn parallel_assignment(
  body: &[Stmt],
  computed_upvalue_keys: bool,
  first_temporary: usize,
  at_entry: bool,
  unchanged_target: impl FnOnce(usize) -> Option<crate::ir::UnchangedTarget>,
  registers_at_end: impl FnOnce() -> (Live, Live),
  constants: &[Constant],
) -> Option<ParallelAssignment> {
  let (_, Reg(base)) = single_store(body.last()?)? else {
    return None;
  };
  let base = *base;
  if first_temporary > base {
    return None;
  }
  let mut targets = staged_store_targets(body, base, first_temporary, true);
  let staged_count = targets.len();
  if staged_count == 0 {
    return None;
  }
  let registers_at_end = std::cell::LazyCell::new(registers_at_end);
  let tail = unchanged_target(staged_count);
  let saved_address = tail.and_then(|target| target.saved_address);
  let first_temporary = saved_address.map_or(first_temporary, |slot| slot.min(first_temporary));
  let unchanged = tail.map(|target| Reg(target.register));
  if let [target] = targets.as_slice() {
    if unchanged.is_none() && first_temporary == base && body.len() >= 2 {
      let start = body.len() - 2;
      if let Some((Reg(dst), source @ (Reg(_) | RetainedLocal(_) | Nil))) =
        single_store(&body[start])
      {
        let slots = bit(base);
        let (live, captured) = *registers_at_end;
        if *dst == base
          && match source {
            Nil => matches!(target, Reg(_) | Field(..)) && follows_clear(&body[..start], base),
            _ => !matches!(target, Reg(_)),
          }
          && source.reads() & !Live::below(base) == Live::EMPTY
          && (live | captured) & slots == Live::EMPTY
        {
          // A staged nil or a copy before an omitted self-assignment
          // still occupies a slot while the visible store executes.
          let target = match target {
            Reg(slot) => RetainedLocal(*slot),
            _ => (*target).clone(),
          };
          let stores = vec![
            Stmt::assign(vec![Reg(base)], vec![source.clone()]),
            Stmt::assign(vec![target], vec![RetainedLocal(base)]),
          ];
          return Some(ParallelAssignment {
            start,
            first_temporary,
            statement: Stmt::Locals(slots, stores, LocalScopeEnd::BeforeReuse),
            omitted_target: false,
          });
        }
      }
    }
  }
  let scratch = range(first_temporary, base + staged_count);
  let may_omit_initial_nil = at_entry && first_temporary == base;
  let operands = |body: &[Stmt], last_staged_target: Option<&Expr>, last_value_reads: Live| {
    if let Some((start, values)) = staged_assignment_values(
      body,
      base,
      staged_count,
      may_omit_initial_nil,
      last_staged_target,
    ) {
      if reads(&values) & scratch == Live::EMPTY {
        return Some((start, values));
      }
    }
    let start = operand_setup_start(body, base, true);
    let setup = &body[start..];
    // An operand can use several instructions in its own slot before the
    // assignment stores it, for example when reading a chain of fields.
    if !setup.iter().any(|stmt| {
      matches!(stmt, Stmt::Set(_, values)
      if reads(values) & scratch != Live::EMPTY
        || matches!(values.as_slice(), [Call(..) | Method(..)]))
        || matches!(stmt, Stmt::List(..))
    }) {
      return None;
    }
    let written = assignment_setup_writes(setup);
    let (live, captured) = *registers_at_end;
    // Normalizing these operands must not remove a producer still read by
    // the final value stored directly to its destination.
    if written & (live | captured | last_value_reads) != Live::EMPTY {
      return None;
    }
    let normalized = simplify_assignment_setup(
      setup,
      base,
      range(base, base + staged_count),
      None,
      captured,
      constants,
    );
    let (0, values) = staged_assignment_values(
      &normalized,
      base,
      staged_count,
      may_omit_initial_nil && start == 0,
      last_staged_target,
    )?
    else {
      return None;
    };
    (reads(&values) & scratch == Live::EMPTY).then_some((start, values))
  };
  let before_stores = &body[..body.len() - staged_count];
  // A staged copy back to its original local can precede a store with
  // observable effects. Preserve both operations in bytecode order.
  if first_temporary == base && staged_count >= 2 && matches!(targets.last(), Some(Reg(_))) {
    if let Some((start, values)) =
      staged_assignment_values(before_stores, base, staged_count, false, None)
    {
      let (live, captured) = *registers_at_end;
      if (live | captured) & scratch == Live::EMPTY
        && values.len() == staged_count
        && values
          .iter()
          .all(|v| matches!(v, Reg(src) | RetainedLocal(src) if *src < base))
        && matches!((targets.last(), values.last()),
          (Some(Reg(dst)), Some(Reg(src) | RetainedLocal(src))) if src == dst)
      {
        return Some(ParallelAssignment {
          start,
          first_temporary,
          statement: scoped_copies(base, targets.into_iter().cloned().collect(), values),
          omitted_target: false,
        });
      }
    }
  }
  let last_target = if unchanged.is_some() {
    None
  } else {
    targets.last().copied()
  };
  let staged = operands(before_stores, last_target, Live::EMPTY).or_else(|| {
    let (live, captured) = *registers_at_end;
    surplus_assignment_values(
      before_stores,
      base,
      staged_count,
      first_temporary,
      live | captured,
      constants,
    )
  });
  let mut omitted_target = saved_address.is_some();
  let (producer, values) = if let Some((producer, mut values)) = staged {
    // The last target was assigned to itself. Keep that operand to
    // reproduce the staged copy even after folding its test or lookup.
    // Plain trailing nils can instead use Lua's assignment padding.
    if let Some(binding @ Reg(r)) = unchanged.as_ref().filter(|_| {
      values.len() == staged_count
        && (saved_address.is_some() || staged_count == 1 || !matches!(values.last(), Some(Nil)))
    }) {
      omitted_target = true;
      targets.push(binding);
      values.push(RetainedLocal(*r));
    } else if values.len() <= staged_count {
      use_assignment_padding(&mut values, staged_count);
    }
    (producer, values)
  } else {
    let (last, before_last) = before_stores.split_last()?;
    let (target, value) = single_store(last)?;
    // A fixed one-result VARARG can write the final local directly.
    // A spread would change how many results the assignment consumes.
    if !valid_staged_target(target, base, first_temporary)
      || matches!(value, Spread(_))
      || matches!(value, Varargs) && !matches!(target, Reg(_))
    {
      return None;
    }
    let staged = match operands(before_last, None, value.reads()) {
      Some((producer, mut values)) => {
        if matches!(values.last(), Some(Spread(_))) {
          return None;
        }
        // This copy reads a binding below the temporary frame. Inlining
        // its initializer would shift the operands that were just staged.
        values.push(match value {
          Reg(src) if *src < first_temporary => RetainedLocal(*src),
          _ => value.clone(),
        });
        (producer, values)
      }
      None => {
        let (live, captured) = *registers_at_end;
        PlanDirectOperand {
          base,
          may_omit_initial_nil,
          staged_count,
          live,
          captured,
          constants,
        }
        .plan((before_last, value))?
      }
    };
    targets.push(target);
    staged
  };
  // One destination can still have several evaluated operands.
  if (targets.len() < 2 && values.len() <= targets.len()) || reads(&values) & scratch != Live::EMPTY
  {
    return None;
  }
  let (live, captured) = *registers_at_end;
  if (live | captured) & scratch != Live::EMPTY {
    return None;
  }
  if !omitted_target {
    if let Some((start, first_temporary, targets)) = upvalue_addresses(
      &body[..producer],
      &targets,
      base,
      live | captured | reads(&values),
      computed_upvalue_keys,
    ) {
      return Some(ParallelAssignment {
        start,
        first_temporary,
        statement: Stmt::assign(targets, values),
        omitted_target,
      });
    }
  }
  let setup_start = if first_temporary == base {
    producer
  } else {
    address_setup_start(&body[..producer], first_temporary)
  };
  let prepared_slots = range(first_temporary, base);
  let setup = simplify_assignment_setup(
    &body[setup_start..producer],
    first_temporary,
    prepared_slots,
    None,
    captured,
    constants,
  );
  if setup.len() != prepared_slots.count() {
    return None;
  }
  let prepared = setup
    .iter()
    .enumerate()
    .map(|(index, stmt)| {
      let (Reg(register), value) = single_store(stmt)? else {
        return None;
      };
      (*register == first_temporary + index).then_some(value)
    })
    .collect::<Option<Vec<_>>>()?;
  let mut targets = prepared_assignment_targets(&targets, &prepared, base, Live::EMPTY)?;
  for target in &mut targets {
    if let Reg(slot) = target {
      // The original stores moved into existing bindings below the
      // temporary range, even when their previous values were dead.
      *target = RetainedLocal(*slot);
    }
  }
  Some(ParallelAssignment {
    start: setup_start,
    first_temporary,
    statement: Stmt::assign(targets, values),
    omitted_target,
  })
}

fn use_assignment_padding(values: &mut Vec<Expr>, count: usize) {
  trim_trailing_nils(values, count, &[]);
  pad_assignment(values, count);
}

// A fixed-width list supplies nil for missing results. A call that
// moves to the last position must still supply just one result, even
// when it returns a control variable or a fourth, closing iterator value.
pub(super) fn simplify_padding(
  stmt: &mut Stmt,
  function: &crate::bytecode::NormalizedPrototype<'_>,
  preserve_frame: bool,
) {
  let constants = &function.constants;
  match stmt {
    // In a full assignment the last expression can write an existing
    // destination directly. Implicit padding instead clears a temporary.
    // Reg can also denote an existing outer local, including an
    // implicit nil in Lua 5.1. A regrouped assignment has no single
    // original write to establish the padding's destination.
    Stmt::Set(targets, values)
      if values.len() < targets.len()
        || (!preserve_frame || targets.range().is_some())
          && targets.iter().all(|target| matches!(target, Reg(_))) =>
    {
      simplify_assignment_padding(values, targets.len(), constants);
    }
    Stmt::Each(_, _, controls, ..) => {
      if trim_trailing_nils(controls, function.compiler.loops.generic_inputs, constants) {
        keep_one_result(controls);
      }
    }
    _ => {}
  }
}

pub(crate) fn simplify_assignment_padding(
  values: &mut Vec<Expr>,
  count: usize,
  constants: &[Constant],
) {
  if trim_trailing_nils(values, count, constants) {
    pad_assignment(values, count);
  }
}

fn trim_trailing_nils(values: &mut Vec<Expr>, count: usize, constants: &[Constant]) -> bool {
  // Implicit nils still fill all the destinations. An excess expression
  // clears a separate temporary before any stores or their metamethods.
  if values.len() > count {
    return false;
  }
  let original = values.len();
  while let [_, .., last] = values.as_slice() {
    if !matches!(last, Nil | PaddedNil)
      && !matches!(last, K(k) if constants.get(*k) == Some(&Constant::Nil))
    {
      break;
    }
    values.pop();
  }
  original != values.len()
}

fn keep_one_result(values: &mut [Expr]) {
  if let Some(last @ (Call(..) | Method(..) | Varargs)) = values.last_mut() {
    *last = SingleResult(Box::new(std::mem::replace(last, Nil)));
  }
}

fn pad_assignment(values: &mut [Expr], count: usize) {
  if values.len() < count {
    keep_one_result(values);
  }
  if matches!(values, [Nil]) && count > 1 {
    values[0] = PaddedNil;
  }
}

// For "local a, b = read()  t.x, t.y = a, b", Lua saves a above the
// result slots, stores b directly, then stores the saved copy. Preserve
// both locals so a metamethod still observes the same two writes.
fn stored_result_fields(body: &[Stmt], live: Live) -> Option<(usize, Stmt)> {
  let [.., producer, copy, right, left] = body else {
    return None;
  };
  let (Reg(temp), RetainedLocal(first) | Reg(first)) = single_store(copy)? else {
    return None;
  };
  let (lhs @ Field(left_table, left_key), Reg(saved)) = single_store(left)? else {
    return None;
  };
  let (rhs @ Field(right_table, right_key), Reg(second)) = single_store(right)? else {
    return None;
  };
  if temp != saved
    || *temp != first + 2
    || *second != first + 1
    || live.contains(*temp)
    || left_table != right_table
    || !matches!((left_key.as_ref(), right_key.as_ref()), (K(a), K(b)) if a < b)
  {
    return None;
  }
  match left_table.as_ref() {
    Reg(base) | RetainedLocal(base) if base < first => {}
    TableUpvalue(_) => {}
    _ => return None,
  }
  copied_results(producer, *first, 2)?;
  let fields = vec![lhs.clone(), rhs.clone()];
  let values = vec![RetainedLocal(*first), RetainedLocal(*second)];
  Some((body.len() - 3, Stmt::assign(fields, values)))
}

fn staged_indexed_assignment(
  body: &[Stmt],
  following: &[(Stmt, Live)],
  live: Live,
  settings: &Simplification<'_>,
) -> Option<(usize, Stmt)> {
  let (Field(..), Reg(base)) = single_store(body.last()?)? else {
    return None;
  };
  let base = *base;
  let valid_target = |target: &Expr| match target {
    Field(table, key) => {
      matches!(table.as_ref(), Reg(slot) if *slot < base)
        && matches!(key.as_ref(), Reg(_) | RetainedLocal(_) | K(_))
        && (target.reads() & !Live::below(base)) == Live::EMPTY
    }
    Reg(dst) => *dst < base,
    Global(_) | Up(_) => true,
    _ => false,
  };
  let mut targets = Vec::new();
  for stmt in body.iter().rev() {
    let Some((target, Reg(value))) = single_store(stmt) else {
      break;
    };
    if *value != base + targets.len() || !valid_target(target) {
      break;
    }
    targets.push(target);
  }
  let before_stores = &body[..body.len() - targets.len()];
  let (producer, values) =
    if let Some(results) = staged_call_values(before_stores, base, targets.len()) {
      results
    } else {
      let (last, staged) = before_stores.split_last()?;
      let (target, value) = single_store(last)?;
      if !valid_target(target)
        || !matches!(
          value,
          Reg(_) | RetainedLocal(_) | K(_) | Bool(_) | Nil | Call(..) | Method(..) | Table { .. }
        )
      {
        return None;
      }
      let producer = staged.len().checked_sub(targets.len())?;
      let mut values = staged[producer..]
        .iter()
        .enumerate()
        .map(|(offset, stmt)| {
          let (Reg(slot), value) = single_store(stmt)? else {
            return None;
          };
          (*slot == base + offset).then(|| value.clone())
        })
        .collect::<Option<Vec<_>>>()?;
      values.push(value.clone());
      targets.push(target);
      (producer, values)
    };
  if targets.len() < 2 {
    return None;
  }

  let indexed = targets.iter().fold(Live::EMPTY, |slots, target| {
    slots
      | match target {
        Field(..) => target.reads(),
        _ => Live::EMPTY,
      }
  });
  let reuses = |slot| {
    following_call_at(following, slot)
      || match following.last() {
        Some((Stmt::For(.., frame) | Stmt::Each(.., frame), _)) => frame.base == slot,
        Some((Stmt::If(test, ..), _)) => guard_call_at(test, slot),
        Some((
          Stmt::Return {
            site: Some(ReturnSite { base: start, .. }),
            values,
          },
          _,
        )) => *start == slot && (values.len() > 1 || matches!(values.as_slice(), [Spread(_)])),
        _ => false,
      }
  };
  let terminal = settings.try_terminal_assignments
    && matches!(following, [(Stmt::Return { values, .. }, _)]
      if matches!(values.as_slice(), [] | [Reg(_) | RetainedLocal(_)]));
  // An allocation at this base proves the prepared operands were temporary.
  // A direct return leaves no subsequent allocations to constrain the base.
  // In that case, try the contiguous indexed setup and check its live slots
  // and the constant order below.
  let staged = (0..base)
    .rev()
    .zip(before_stores[..producer].iter().rev())
    .map_while(|(slot, statement)| {
      let (Reg(dst), value) = single_store(statement)? else {
        return None;
      };
      (*dst == slot && indexed.contains(slot)).then_some((slot, value))
    });
  let mut prepared = Vec::new();
  let mut base_confirmed = false;
  for (slot, value) in staged {
    prepared.push(value);
    // A pair of nonlocal receivers also exposes the staging base without a
    // subsequent allocation. Lua loads both before storing either field.
    let nonlocal_pair = matches!(prepared.as_slice(), [Global(_) | Up(_), Global(_) | Up(_)])
      && matches!(targets.as_slice(), [Field(left, left_key), Field(right, right_key)]
        if matches!((&**left, &**right, &**left_key, &**right_key),
          (Reg(a), Reg(b), K(x), K(y)) if *a == slot && *b == slot + 1 && x < y));
    // Loading an interned boolean or nil with LOADK proves the key
    // overflowed an RK operand. A local initializer would use LOADBOOL
    // or LOADNIL. The address frame is temporary even at a final return.
    let wide_key = matches!(value, K(index) if *index >= 256
      && matches!(settings.constants.get(*index), Some(Constant::Bool(_) | Constant::Nil)))
      && targets
        .iter()
        .any(|t| matches!(t, Field(_, key) if matches!(&**key, Reg(r) if *r == slot)));
    if reuses(slot) || nonlocal_pair || wide_key {
      base_confirmed = true;
      break;
    }
  }
  if !base_confirmed {
    if !terminal {
      return None;
    }
    let start = producer - prepared.len();
    let occupied = body[..start].iter().fold(
      settings.parameters
        | settings.branch_inputs
        | settings.loop_outer_slots
        | settings.iterator_values,
      |slots, stmt| slots | stmt.free_registers(),
    );
    // Stop above a binding that already existed before these operands.
    if let Some(slot) = (base - prepared.len()..base).rfind(|&slot| occupied.contains(slot)) {
      prepared.truncate(base - slot - 1);
    }
  }
  if prepared.is_empty() {
    return None;
  }
  let slot = base - prepared.len();
  let temporaries = range(slot, base + targets.len());
  if (live | reads(&values) | settings.cells) & temporaries != Live::EMPTY {
    return None;
  }
  prepared.reverse();
  let recovered = prepared_assignment_targets(&targets, &prepared, base, settings.cells)?;
  let start = producer - prepared.len();
  assignment_constants_in_order(
    &body[..start],
    &recovered,
    &values,
    settings.constants,
    |_| false,
  )
  .then_some((start, Stmt::assign(recovered, values)))
}

// Lua interns the field keys on the left before it emits the method lookup
// on the right. A receiver already in a local slot needs no additional copy.
fn ordered_method_fields(targets: &[&Expr], values: &[Expr], constants: &[Constant]) -> bool {
  let [Method(receiver, name, args, _)] = values else {
    return false;
  };
  let (Reg(register) | RetainedLocal(register)) = receiver.as_ref() else {
    return false;
  };
  let Some(Field(_, first)) = targets.first() else {
    return false;
  };
  let K(key) = first.as_ref() else {
    return false;
  };
  args.is_empty()
    && constants
      .get(key + targets.len())
      .and_then(Constant::as_string)
      .and_then(crate::dialect::constant_text)
      == Some(name.as_str())
    && targets.iter().enumerate().all(|(offset, target)| {
      matches!(target, Field(table, field)
        if matches!(table.as_ref(), Reg(slot) if slot == register)
          && matches!(field.as_ref(), K(index) if *index == key + offset))
    })
}

// Recover calls and stores without moving any receiver read past the call
// or changing the right-to-left order of the stores.
fn staged_field_assignment(
  body: &[Stmt],
  following: &[(Stmt, Live)],
  live: Live,
  settings: &Simplification<'_>,
  following_call_base: Option<usize>,
  terminal: bool,
) -> Option<(usize, Stmt, usize)> {
  let mut base = None;
  let mut targets = Vec::new();
  let mut fields = 0;
  for stmt in body.iter().rev() {
    let Stmt::Set(to, from) = stmt else { break };
    let ([target], [Reg(value)]) = (to.as_slice(), from.as_slice()) else {
      break;
    };
    let first = *base.get_or_insert(*value);
    if *value != first + targets.len() {
      break;
    }
    match target {
      Field(table, key)
        if matches!(table.as_ref(), Reg(slot) | RetainedLocal(slot) if *slot < first)
          && matches!(key.as_ref(), K(_)) =>
      {
        fields += 1;
      }
      Reg(slot) if *slot < first => {}
      Up(_) | Global(_) => {}
      _ => break,
    }
    targets.push(target);
  }
  let base = base?;
  let count = targets.len();
  if fields == 0 || count < 2 || following_call_at(following, base + count) {
    return None;
  }
  let (producer, values) = staged_call_values(&body[..body.len() - count], base, count)?;
  let occupied = live | reads(&values);
  // The next call can reuse the first result slot. A table declaration there
  // followed by the loop's hidden controls also rules out reserved result locals.
  let reused_for_loop = matches!(following,
    [.., (Stmt::For(.., frame) | Stmt::Each(.., frame), _), (next, _)]
      if next.table_destination() == Some(base) && frame.base == base + 1);
  // Multiple return values and returned calls occupy temporary slots.
  // A single returned local can still refer directly to a reserved slot.
  let reused_for_return = matches!(following.last(),
    Some((Stmt::Return { site: Some(ReturnSite { base: slot, .. }), values }, _)) if *slot == base
      && (values.len() > 1 || matches!(values.as_slice(), [Call(..) | Method(..) | Varargs | Spread(_)])));
  // An assigned call uses the same temporary base after its result has
  // been folded into the destination's existing local slot.
  let reused_for_assignment = matches!(following.last(), Some((Stmt::Set(to, from), _))
    if matches!((to.as_slice(), from.as_slice()),
      ([Reg(dst)], [Call(_, _, slot) | Method(_, _, _, slot)]) if *dst < base && *slot == base));
  let reused_for_arithmetic = matches!(following.last(), Some((Stmt::Set(to, from), _))
    if matches!((to.as_slice(), from.as_slice()),
      ([Field(..)], [Binary(_, _, _, Some(slot))]) if *slot == base));
  let receivers = if reused_for_loop
    || reused_for_return
    || reused_for_assignment
    || reused_for_arithmetic
    // Substitution can absorb the next operand into its store. The
    // original input slot still establishes reuse of the call frame.
    || matches!(following.last(), Some((Stmt::Set(to, from), _)) if to.temporary_base(from) == Some(base))
    || following_call_base == Some(base)
    || following_call_at(following, base)
    || terminal && ordered_method_fields(&targets, &values, settings.constants)
  {
    !settings.cells
  } else {
    settings.parameters & !settings.cells
  };
  // Literal keys on these local receivers need no receiver temporaries.
  if fields == count
    && targets.iter().all(|target| {
      matches!(target, Field(table, _) if matches!(table.as_ref(), Reg(r) | RetainedLocal(r) if receivers.contains(*r)))
    })
    && occupied & crate::registers::range(base, base + count) == Live::EMPTY
  {
    return Some((producer, Stmt::assign(targets.into_iter().cloned().collect(), values), base));
  }
  let first_table = base.checked_sub(fields)?;
  let start = producer.checked_sub(fields)?;
  let temporaries = crate::registers::range(first_table, base + count);
  if occupied & temporaries != Live::EMPTY {
    return None;
  }

  // Lua evaluates the indexed targets from left to right before the call,
  // even when only some destinations are fields.
  let lower_register =
    |expr: &Expr| matches!(expr, Reg(slot) | RetainedLocal(slot) if *slot < first_table);
  let mut staged = (first_table..base).zip(&body[start..producer]);
  let targets = targets
    .into_iter()
    .map(|target| match target {
      Field(table, key) => {
        let (slot, Stmt::Set(to, from)) = staged.next()? else {
          return None;
        };
        match (to.as_slice(), from.as_slice()) {
          ([Reg(dst)], [receiver])
            if *dst == slot
              && matches!(table.as_ref(), Reg(table) if *table == slot)
              && (matches!(receiver, Up(_) | Global(_))
                || matches!(receiver, Field(table, index) if lower_register(table)
                  && (lower_register(index) || matches!(index.as_ref(), K(k) if *k < 256)))) =>
          {
            Some(Field(Box::new(receiver.clone()), key.clone()))
          }
          _ => None,
        }
      }
      Reg(slot) if *slot >= first_table => None,
      _ => Some(target.clone()),
    })
    .collect::<Option<Vec<_>>>()?;
  Some((start, Stmt::assign(targets, values), base))
}
