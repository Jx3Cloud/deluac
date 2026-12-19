//! Infer a role from an initializer and every subsequent write to that binding.
use super::{Constant, Hints};
use crate::ir::{Expr, Node, UnaryOp};
use Expr::*;

#[derive(Clone, Copy)]
pub(super) enum Updates {
  Text,
  Boolean(bool),
  Flag,
  Counter,
  OneBased,
  Index,
  Total,
}

impl Updates {
  pub(super) fn initial(names: &Hints, slot: usize, value: &Expr) -> Option<Self> {
    if !names.readable || names.node.written_captures.contains(slot) {
      return None;
    }
    let value = initializer(value);
    if let Some(b) = boolean(names.node, value) {
      return Some(Self::Boolean(b));
    }
    match value {
      K(k) if number(names.node, *k, 0) => Some(Self::Counter),
      K(k) if number(names.node, *k, 1) => Some(Self::OneBased),
      _ if names.aliases.is_text(names.node, value) => Some(Self::Text),
      _ => None,
    }
  }

  pub(super) fn update(self, node: &Node, slot: usize, value: &Expr) -> Option<Self> {
    let value = initializer(value);
    match self {
      Self::Text => extends_text(value, slot).then_some(self),
      Self::Boolean(_) | Self::Flag => {
        if let Unary(UnaryOp::Not | UnaryOp::MaterializedNot, arg) = value {
          return matches!(**arg, Reg(r) | RetainedLocal(r) if r == slot).then_some(Self::Flag);
        }
        let b = boolean(node, value)?;
        Some(if matches!(self, Self::Boolean(was) if was == b) {
          self
        } else {
          Self::Flag
        })
      }
      Self::Counter | Self::OneBased | Self::Index | Self::Total => {
        let Binary("+", left, right, _) = value else {
          return None;
        };
        let delta = match (left.as_ref(), right.as_ref()) {
          (Reg(r) | RetainedLocal(r), d) | (d, Reg(r) | RetainedLocal(r)) if *r == slot => d,
          _ => return None,
        };
        if delta.reads().contains(slot) {
          None
        } else if matches!(delta, K(k) if number(node, *k, 1)) {
          Some(self)
        } else {
          matches!(self, Self::Counter | Self::Total).then_some(Self::Total)
        }
      }
    }
  }

  // Do not assume a running sum when a variable stride also
  // addresses the table, regardless of which use comes first.
  pub(super) fn indexed(self) -> Option<Self> {
    match self {
      Self::Counter | Self::OneBased | Self::Index => Some(Self::Index),
      Self::Total => None,
      _ => Some(self),
    }
  }

  pub(super) fn name(self) -> Option<&'static str> {
    match self {
      Self::Text => Some("text"),
      Self::Flag => Some("flag"),
      Self::Index => Some("index"),
      Self::Counter => Some("count"),
      Self::Total => Some("total"),
      _ => None,
    }
  }
}

fn initializer(e: &Expr) -> &Expr {
  match e {
    RetainedInitializer(value) => value,
    _ => e,
  }
}

fn boolean(node: &Node, value: &Expr) -> Option<bool> {
  match value {
    Bool(b) => Some(*b),
    K(k) => match node.f.constants.get(*k)? {
      Constant::Bool(b) => Some(*b),
      _ => None,
    },
    _ => None,
  }
}

pub(super) fn number(node: &Node, index: usize, expected: u8) -> bool {
  match node.f.constants.get(index) {
    Some(Constant::Integer(value)) => *value == i64::from(expected),
    Some(Constant::Number(bits)) => {
      *bits
        == if node.f.number == 4 {
          u64::from(f32::from(expected).to_bits())
        } else {
          f64::from(expected).to_bits()
        }
    }
    _ => false,
  }
}

// Concatenating a value with itself or another operand is evidence
// for a name only. A __concat metamethod can return any Lua value.
fn extends_text(value: &Expr, slot: usize) -> bool {
  let Binary("..", left, right, _) = value else {
    return false;
  };
  [left, right].iter().any(|operand| {
    matches!(operand.as_ref(), Reg(r) | RetainedLocal(r) if *r == slot)
      || extends_text(operand, slot)
  })
}
