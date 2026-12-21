//! Select source layouts for boolean conversions and return values.

use super::{fallback, guard, operand, LayoutChoice, Materialization, RegisterFrame};
use crate::bytecode::{fields, Op, Word};
use crate::func::{Constant, Layout};
use crate::ir::{Expr, Node, Stmt, UnaryOp};
use crate::pass::Plan;
use crate::registers::{range, Registers};

pub(super) enum BooleanConversion<'a> {
  Inline(&'a Expr),
  Guard(&'a Expr),
}

pub(super) fn boolean_conversion<'a>(expr: &'a Expr, n: &Node) -> Option<BooleanConversion<'a>> {
  if !n.readable_syntax() {
    return None;
  }
  // Materialized negations can carry a required temporary.
  let Expr::Unary(UnaryOp::Not, inner) = expr else {
    return None;
  };
  let Expr::Unary(UnaryOp::Not, test) = inner.as_ref() else {
    return None;
  };
  // In Lua 5.1.2 a truthy jump can skip the new literal, making
  // '(x or y) and true or false' return x itself. Earlier operands
  // of an 'and' chain still have to pass through its final test.
  let mut tail = test.as_ref();
  while let Expr::Binary("and", _, last, _) = tail {
    tail = last;
  }
  if n.f.compiler.may_jump_on_true_literal
    && matches!(
      tail,
      Expr::Binary("or", ..) | Expr::K(_) | Expr::Bool(_) | Expr::Nil
    )
  {
    Some(BooleanConversion::Guard(test))
  } else {
    Some(BooleanConversion::Inline(test))
  }
}

pub(super) enum ReturnPlan<'a> {
  Materialized(Materialization<'a>),
  Array {
    first: usize,
    fields: &'a [(Option<Expr>, Expr)],
  },
  Local {
    target: usize,
    value: &'a Expr,
    declare: bool,
  },
  Values(Vec<Expr>),
}

pub(super) struct PlanReturn<'stmt, 'context, 'code> {
  pub statement: &'stmt Stmt,
  pub node: &'context Node<'code>,
  pub frame: &'context RegisterFrame,
}

impl<'stmt, Choose: FnMut(LayoutChoice) -> bool> Plan<Choose> for PlanReturn<'stmt, '_, '_> {
  type Output = Option<ReturnPlan<'stmt>>;

  fn plan(&self, mut choose: Choose) -> Self::Output {
    let Self {
      statement: stmt,
      node: n,
      frame,
    } = *self;
    let Stmt::Return { site, values } = stmt else {
      return None;
    };
    if let [value] = values.as_slice() {
      if let Some(operand) = fallback::for_consumer(stmt, value, None, n, frame.locals) {
        if choose(LayoutChoice::MaterializeFallback(0)) {
          return Some(ReturnPlan::Materialized(operand));
        }
      }
      if let Some(site) = site {
        let target = site.base;
        let code = site.through(&n.f.code)?;
        if let Some((first, fields)) = returned_array(value, target, code, n, frame.locals) {
          if choose(LayoutChoice::ReturnedArray) {
            return Some(ReturnPlan::Array { first, fields });
          }
        }
        let bound = frame.locals.contains(target);
        if (bound || matches!(value, Expr::Reg(_) | Expr::RetainedLocal(_)))
          && !(n.captured | frame.cells).contains(target)
          && return_local_write(code, target, value)
          && choose(LayoutChoice::ReturnLocal)
        {
          return Some(ReturnPlan::Local {
            target,
            value,
            declare: !bound,
          });
        }
      }
    }
    false_fallback_values(values, choose).map(ReturnPlan::Values)
  }
}

fn returned_array<'a>(
  value: &'a Expr,
  target: usize,
  code: &[Word],
  n: &Node,
  locals: Registers,
) -> Option<(usize, &'a [(Option<Expr>, Expr)])> {
  let Expr::Table { base, fields, .. } = value else {
    return None;
  };
  if *base != target || fields.is_empty() {
    return None;
  }
  let first = operand::returned_array_base(code, target, fields.len())?;
  let locals = locals | n.cells;
  let staged = range(first, target);
  (locals == Registers::below(first)
    && n.captured & staged == Registers::EMPTY
    && fields.iter().all(|(key, item)| {
      key.is_none()
        && !matches!(item, Expr::Spread(_))
        && item.reads() & !locals == Registers::EMPTY
    }))
  .then_some((first, fields))
}

pub(super) fn false_fallback_values(
  values: &[Expr],
  mut choose: impl FnMut(LayoutChoice) -> bool,
) -> Option<Vec<Expr>> {
  let mut alternatives = None;
  for (index, value) in values.iter().enumerate() {
    if let Some(value) = guard::false_fallback(value) {
      if choose(LayoutChoice::FalseFallback(index)) {
        alternatives.get_or_insert_with(|| values.to_vec())[index] = value;
      }
    }
  }
  alternatives
}

pub(super) fn assigned_result<'stmt>(
  statement: &'stmt Stmt,
  node: &Node,
  frame: &RegisterFrame,
) -> Option<ReturnPlan<'stmt>> {
  let Stmt::Return {
    site: Some(site),
    values,
  } = statement
  else {
    return None;
  };
  let [value] = values.as_slice() else {
    return None;
  };
  // Lua wrote the result into an existing local before returning it.
  // Returning the expression directly would allocate above that local.
  let target = site.base;
  (frame.locals.contains(target)
    && !(node.captured | frame.cells).contains(target)
    && assigned_before_return(site.instructions(&node.f.code)?, target, value))
  .then_some(ReturnPlan::Local {
    target,
    value,
    declare: false,
  })
}

fn assigned_before_return(code: &[Word], target: usize, value: &Expr) -> bool {
  match value {
    // A direct return of a register emits no assignment.
    Expr::Reg(_) | Expr::RetainedLocal(_) | Expr::Spread(_) => false,
    // A closure can be followed by its capture descriptors.
    Expr::Closure { base, .. } => *base == target,
    Expr::Field(..) | Expr::Unary(..) | Expr::Binary(..) => {
      return_local_write(code, target, value)
        || code.last_chunk::<2>().is_some_and(|words| {
          let (op, to, ..) = fields(words[0]);
          to == target
            && (op.is_plain_load() || op.is_operator())
            && matches!(fields(words[1]), (Op::Return, slot, 2, ..) if slot == target)
        })
    }
    _ => return_local_write(code, target, value),
  }
}

fn return_local_write(code: &[Word], dst: usize, value: &Expr) -> bool {
  if matches!(value, Expr::Binary(..)) && value.is_boolean() {
    return code.last_chunk::<3>().is_some_and(|words| {
      operand::boolean_result(words[0], words[1]) == Some(dst)
        && matches!(fields(words[2]), (Op::Return, slot, 2, ..) if slot == dst)
    });
  }
  if !matches!(
    value,
    Expr::Reg(_)
      | Expr::RetainedLocal(_)
      | Expr::K(_)
      | Expr::Bool(_)
      | Expr::Nil
      | Expr::PaddedNil
      | Expr::Varargs
  ) {
    return false;
  }
  code.last_chunk::<2>().is_some_and(|words| {
    if !matches!(fields(words[1]), (Op::Return, slot, 2, _, _) if slot == dst) {
      return false;
    }
    match (fields(words[0]), value) {
      ((Op::Move, to, from, _, _), Expr::Reg(r) | Expr::RetainedLocal(r)) => {
        to == dst && from == *r && to != from
      }
      ((Op::Vararg, to, 2, ..), Expr::Varargs) => to == dst,
      ((Op::LoadK, to, _, _, k), Expr::K(index)) => to == dst && k == *index,
      ((Op::LoadBool, to, bit, 0, _), Expr::Bool(value)) => to == dst && bit == usize::from(*value),
      ((Op::LoadNil, to, end, _, _), Expr::Nil | Expr::PaddedNil) => to == dst && end == dst,
      _ => false,
    }
  })
}

pub(super) fn is_negative_zero(layout: Layout, value: &Constant) -> bool {
  !layout.integral
    && matches!(
      (layout.number, value),
      (4, Constant::Number(0x8000_0000)) | (8, Constant::Number(0x8000_0000_0000_0000))
    )
}
