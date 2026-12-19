//! Infer a receiver only from related methods of a single local binding.

use super::{Assignments, Binding, Hints};
use crate::bytecode::{fields, Op, Operand};
use crate::ir::{Expr, Node};
use crate::render::key;
use std::collections::{HashMap, HashSet};
use Expr::*;

#[derive(Default)]
struct Methods<'a> {
  // T.__index = T gives instance methods access to fields on T.
  indexed: bool,
  definitions: HashMap<&'a str, Option<usize>>,
  called: HashSet<usize>,
}

#[derive(Default)]
pub(super) struct Owners<'a> {
  tables: HashMap<Binding, Methods<'a>>,
}

impl Owners<'_> {
  pub(super) fn is_prototype(&self, binding: &Binding) -> bool {
    self.tables.get(binding).is_some_and(|m| m.indexed)
  }
}

impl<'a> Assignments<'a> {
  pub(super) fn member(
    &mut self,
    hints: &Hints<'a, '_>,
    owner: &Expr,
    field: &Expr,
    value: Option<&Expr>,
  ) {
    let (Reg(r) | RetainedLocal(r)) = owner else {
      return;
    };
    let Some(field) = key(hints.node, field) else {
      return;
    };
    let binding = self.binding(*r);
    if hints.node.children.is_empty() && field != "__index" {
      return;
    }
    let methods = self.owners.tables.entry(binding).or_default();
    if field == "__index" {
      methods.indexed = !methods.definitions.contains_key(field)
        && matches!(value, Some(Reg(s) | RetainedLocal(s)) if r == s);
    }
    let prototype = match value {
      Some(Closure { prototype, .. }) => Some(*prototype),
      _ => None,
    };
    // A replacement, even on another path, invalidates the link.
    methods
      .definitions
      .entry(field)
      .and_modify(|id| *id = None)
      .or_insert(prototype);
  }

  pub(super) fn method_call(&mut self, owner: &Expr, name: &str) {
    let (Reg(r) | RetainedLocal(r)) = owner else {
      return;
    };
    let binding = self.binding(*r);
    if let Some(methods) = self.owners.tables.get_mut(&binding) {
      if let Some(Some(id)) = methods.definitions.get(name) {
        methods.called.insert(*id);
      }
    }
  }

  pub(super) fn receivers(&self, parent: &Node) -> HashSet<usize> {
    let mut result = HashSet::new();
    for (binding, methods) in &self.owners.tables {
      if self.bindings.get(binding).is_some_and(|b| b.single_value) {
        methods.infer(parent, &mut result);
      }
    }
    result
  }
}

impl Methods<'_> {
  fn infer(&self, parent: &Node, receivers: &mut HashSet<usize>) {
    let mut users = HashSet::new();
    let mut called = HashSet::new();
    for i in self.definitions.values().flatten() {
      let Some(child) = parent.children.get(*i) else {
        continue;
      };
      if !child.parameter_names.unchanged.contains(0) {
        continue;
      }

      // Consult normalized operations so the method call survives
      // expression folding, even inside a return or a condition.
      for &word in child.f.code.iter() {
        let (op, k) = match fields(word) {
          (op @ (Op::GetTable | Op::Method), _, 0, k, _) | (op @ Op::SetTable, 0, k, ..) => (op, k),
          _ => continue,
        };
        let Operand::Constant(k) = Operand::decode(k) else {
          continue;
        };
        let Some(name) = key(child, &K(k)) else {
          continue;
        };
        users.insert(*i);
        match op {
          Op::Method => {
            let Some(Some(target)) = self.definitions.get(name) else {
              continue;
            };
            if target != i {
              receivers.insert(child.f.id);
              called.insert(*target);
            }
          }
          Op::SetTable if self.indexed => {
            receivers.insert(child.f.id);
          }
          _ => {}
        }
      }
    }
    // A caller is stronger evidence for a getter than reading a
    // field alone. A callback that ignores its first argument stays
    // an ordinary function even if a sibling called it with a colon.
    for i in users {
      if called.contains(&i) || self.called.contains(&i) {
        receivers.insert(parent.children[i].f.id);
      }
    }
  }
}
