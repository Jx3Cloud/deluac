//! Identify tables by consistent indexed writes to a fresh binding.
use super::{key, prefixed, Aliases, Assignment, Assignments, Binding};
use crate::func::Constant;
use crate::ir::{Expr, Node};
use std::collections::HashMap;
use Expr::*;

#[derive(Clone, Copy)]
pub(super) enum Keys {
  Sequence,
  Map,
}

pub(super) fn iteration_keys(node: &Node, aliases: &Aliases, iter: &[Expr]) -> Option<Keys> {
  match iter {
    [f, _, ..] if node.readable_syntax() && aliases.symbol(node, f) == Some(("", "next")) => {
      Some(Keys::Map)
    }
    [Spread(call)] => {
      let Call(f, ..) = call.as_ref() else {
        return None;
      };
      match aliases.symbol(node, f)? {
        ("", "ipairs") => Some(Keys::Sequence),
        ("", "pairs") => Some(Keys::Map),
        _ => None,
      }
    }
    _ => None,
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Contents<'a> {
  Empty,
  Members,
  Sequence,
  Entries,
  ByField(&'a str),
  ByIndex(Binding),
  Mixed,
}

impl Contents<'_> {
  pub(super) fn name(&self, bindings: &HashMap<Binding, Assignment>) -> Option<String> {
    match self {
      Self::Members => Some("members".into()),
      Self::Sequence => Some("results".into()),
      // Wait for all updates. A later assignment can invalidate
      // an apparent sequence counter, even through a capture.
      Self::ByIndex(key) if bindings.get(key)?.is_index() => Some("results".into()),
      Self::Entries => Some("entries".into()),
      Self::ByField(field) => prefixed("by", field),
      _ => None,
    }
  }
}

impl<'a> Assignments<'a> {
  pub(super) fn indexed_store(
    &mut self,
    node: &'a Node,
    owner: &Expr,
    index: &Expr,
    value: Option<&Expr>,
  ) {
    let (Reg(slot) | RetainedLocal(slot)) = owner else {
      return;
    };
    let binding = self.binding(*slot);
    let key_binding = match index {
      Reg(r) | RetainedLocal(r) => Some(self.binding(*r)),
      _ => None,
    };
    let Some(role) = self.tables.get_mut(&binding) else {
      return;
    };
    let indexed = || match self
      .traversals
      .iter()
      .rev()
      .find(|t| Some(t.index) == key_binding)
    {
      Some(t) => match t.keys {
        Keys::Sequence => Contents::Sequence,
        Keys::Map => Contents::Entries,
      },
      None => key_binding.map_or(Contents::Mixed, Contents::ByIndex),
    };
    // A named member or an array position can instead be part of a record.
    let next = match (index, value) {
      (K(_) | Nil | Bool(_), _) => Contents::Mixed,
      (_, Some(Nil)) => return,
      (_, Some(Bool(true))) => Contents::Members,
      (_, Some(K(k))) => match node.f.constants.get(*k) {
        Some(Constant::Bool(true)) => Contents::Members,
        Some(Constant::Nil) => return,
        _ => indexed(),
      },
      (Field(record, field), Some(Reg(value) | RetainedLocal(value))) if matches!(**record, Reg(r) | RetainedLocal(r) if r == *value) => {
        key(node, field).map_or(Contents::Mixed, Contents::ByField)
      }
      _ => indexed(),
    };
    if *role == Contents::Empty {
      *role = next;
    } else if *role != next {
      *role = Contents::Mixed;
    }
  }
}
