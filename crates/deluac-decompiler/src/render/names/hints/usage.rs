//! Naming evidence from how a binding is used in the simplified body.
use super::{
  library,
  tables::{iteration_keys, Keys},
  Assignments, Binding, Hints, Updates,
};
use crate::ir::{global_name, Expr, Node, Stmt, UnaryOp};
use crate::registers::{slot, Registers};
use crate::render::key;
use std::collections::{HashMap, HashSet};
use Expr::*;

#[derive(Default)]
pub(super) struct Uses<'a> {
  field_inputs: HashMap<usize, Option<&'a str>>,
  inputs: HashMap<Binding, Option<&'static str>>,
  joined: HashSet<Binding>,
  indexed_parameters: Vec<(Binding, usize)>,
  pub called: HashSet<Binding>,
  pub single_globals: HashMap<&'a str, bool>,
  callbacks: Registers,
  tested: Registers,
  used_results: Registers,
  pub fields: HashMap<Binding, Option<String>>,
  pub parameters: HashMap<usize, Option<&'static str>>,
}

impl Uses<'_> {
  // Discarding a result identifies a callback. A predicate must
  // be tested on every call, with no competing use as a value.
  pub(super) fn call_roles(&self) -> impl Iterator<Item = (usize, &str)> {
    let predicates = self.tested & !(self.callbacks | self.used_results);
    [(self.callbacks, "callback"), (predicates, "predicate")]
      .into_iter()
      .filter_map(|(slots, name)| {
        let r = slots.iter().next()?;
        (slots.count() == 1 && !self.parameters.contains_key(&r)).then_some((r, name))
      })
  }

  // Check all fields for conflicts before filtering unhelpful names.
  // Two arguments compared with the same field need distinct roles.
  pub(super) fn field_roles(&self) -> impl Iterator<Item = (usize, &str)> {
    self.field_inputs.iter().filter_map(|(&r, &field)| {
      let name = field?;
      (name != "value"
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && !self.parameters.contains_key(&r)
        && !self
          .field_inputs
          .iter()
          .any(|(&other, &k)| other != r && k == field))
      .then_some((r, name))
    })
  }

  pub(super) fn local_role(&self, binding: &Binding) -> Option<&'static str> {
    match self.inputs.get(binding).copied().flatten()? {
      // Names like "value" say little more than a numbered placeholder.
      "value" | "tbl" => None,
      "items" if self.joined.contains(binding) => Some("parts"),
      name => Some(name),
    }
  }
}

// Once two uses disagree, no later observation can resolve the conflict.
fn suggest<K: Eq + std::hash::Hash, V: Eq>(roles: &mut HashMap<K, Option<V>>, k: K, role: V) {
  roles
    .entry(k)
    .and_modify(|prior| {
      if prior.as_ref() != Some(&role) {
        *prior = None;
      }
    })
    .or_insert(Some(role));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CallResult {
  Discarded,
  Tested,
  Value,
}

pub(super) struct Traversal {
  pub index: Binding,
  pub keys: Keys,
  // Only the bounds of a numeric loop identify a measured sequence.
  list: Option<Binding>,
}

fn unchanged(node: &Node, body: &[Stmt], slots: Registers) -> bool {
  (node.written_captures | node.cells) & slots == Registers::EMPTY
    && !Stmt::any_in(body, |stmt| {
      matches!(stmt, Stmt::Set(to, _) if to.iter().any(|dst|
        matches!(dst, Reg(r) | RetainedLocal(r) if slots.contains(*r))))
    })
}

impl<'a> Assignments<'a> {
  // The loop bound alone could be the length of a string or a
  // different sequence. Require a use of this very index on that
  // binding, and reject updates that can change either operand.
  pub(super) fn traversal(
    &self,
    node: &Node,
    index: usize,
    bounds: &[Expr],
    body: &[Stmt],
  ) -> Option<Traversal> {
    let owner = match bounds {
      [Unary(UnaryOp::Length, _), Unary(UnaryOp::Length, _), ..] => return None,
      [_, Unary(UnaryOp::Length, owner), ..] | [Unary(UnaryOp::Length, owner), _, ..] => owner,
      _ => return None,
    };
    let (Reg(list) | RetainedLocal(list)) = **owner else {
      return None;
    };
    unchanged(node, body, slot(list) | slot(index)).then(|| Traversal {
      index: self.binding(index),
      list: Some(self.binding(list)),
      keys: Keys::Sequence,
    })
  }

  pub(super) fn iteration(
    &self,
    names: &Hints<'_, '_>,
    index: usize,
    iter: &[Expr],
    body: &[Stmt],
  ) -> Option<Traversal> {
    let keys = iteration_keys(names.node, names.aliases, iter)?;
    unchanged(names.node, body, slot(index)).then(|| Traversal {
      index: self.binding(index),
      list: None,
      keys,
    })
  }

  pub(super) fn indexed_item(&self, owner: &Expr, key: &Expr) -> bool {
    if self.traversals.is_empty() {
      return false;
    }
    let (Reg(list) | RetainedLocal(list), Reg(index) | RetainedLocal(index)) = (owner, key) else {
      return false;
    };
    let list = self.binding(*list);
    let index = self.binding(*index);
    self
      .traversals
      .iter()
      .any(|t| t.list == Some(list) && t.index == index)
  }

  fn observe_index(&mut self, hints: &Hints, owner: &Expr, key: &Expr) {
    let (Reg(slot) | RetainedLocal(slot)) = *key else {
      return;
    };
    let binding = self.binding(slot);
    let Some(writes) = self.bindings.get_mut(&binding) else {
      return;
    };
    writes.updates = writes.updates.and_then(Updates::indexed);
    if matches!(writes.updates, Some(Updates::Index)) {
      if let Some(input) = parameter(hints.node, owner) {
        if input != 0 || !hints.receiver {
          self.uses.indexed_parameters.push((binding, input));
        }
      }
    }
  }

  // Finish checking the index before naming the sequence it selects.
  pub(super) fn sequence_inputs(&mut self) {
    for (key, r) in self.uses.indexed_parameters.drain(..) {
      if self.bindings.get(&key).is_some_and(|w| w.is_index()) {
        suggest(&mut self.uses.parameters, r, "items");
      }
    }
  }

  pub(super) fn inspect_reads(&mut self, hints: &Hints<'a, '_>, stmt: &Stmt) {
    match stmt {
      Stmt::Set(dst, values) => {
        for (i, target) in dst.iter().enumerate() {
          if let Field(owner, field) = target {
            let value = values.get(i);
            if hints.readable {
              self.member(hints, owner, field, value);
              self.indexed_store(hints.node, owner, field, value);
              if appends(hints.node, owner, field) {
                self.input_role(owner, "items");
              }
            }
            if let Some(value) = value {
              self.store(hints, field, value);
            }
          }
          self.expression(hints, target);
        }
        self.expressions(hints, values);
      }
      Stmt::Call { expression, .. } => self.inspect_value(hints, expression, CallResult::Discarded),
      Stmt::Return { values, .. }
      | Stmt::List(_, _, values)
      | Stmt::For(_, values, ..)
      | Stmt::Each(_, _, values, ..) => self.expressions(hints, values),
      Stmt::If(c, ..) | Stmt::While(_, c, ..) | Stmt::Repeat(_, c, ..) => {
        self.inspect_value(hints, c, CallResult::Tested)
      }
      Stmt::ElseIf(arms, _) => {
        for (c, _) in arms {
          self.inspect_value(hints, c, CallResult::Tested);
        }
      }
      _ => {}
    }
  }

  fn expressions(&mut self, hints: &Hints<'a, '_>, values: &[Expr]) {
    for value in values {
      self.expression(hints, value);
    }
  }

  fn expression(&mut self, hints: &Hints<'a, '_>, e: &Expr) {
    self.inspect_value(hints, e, CallResult::Value);
  }

  fn inspect_value(&mut self, hints: &Hints<'a, '_>, e: &Expr, usage: CallResult) {
    match e {
      // Count stores as well as loads. A later write must still reach the
      // environment after we introduce a local initialized from this global.
      Global(k) if hints.aliases.global_aliases != Registers::EMPTY => {
        if let Some(name) = global_name(hints.node.f, *k) {
          self
            .uses
            .single_globals
            .entry(name)
            .and_modify(|once| *once = false)
            .or_insert(true);
        }
      }
      Call(f, args, _) => {
        if let Reg(slot) | RetainedLocal(slot) = **f {
          self.uses.called.insert(self.binding(slot));
        }
        if hints.readable {
          if let Some(r) = parameter(hints.node, f) {
            match usage {
              CallResult::Discarded => self.uses.callbacks |= slot(r),
              CallResult::Tested => self.uses.tested |= slot(r),
              CallResult::Value => self.uses.used_results |= slot(r),
            }
          }
          let roles = library::signature(hints, f, args).inputs;
          self.arguments(hints.node, args.iter(), roles);
        }
        self.expression(hints, f);
        self.expressions(hints, args);
      }
      Method(receiver, name, args, _) => {
        if hints.readable {
          self.method_call(receiver, name);
          let roles = library::method(hints, receiver, name, args).inputs;
          self.arguments(
            hints.node,
            std::iter::once(receiver.as_ref()).chain(args),
            roles,
          );
        }
        self.expression(hints, receiver);
        self.expressions(hints, args);
      }
      Field(owner, field) => {
        if hints.readable {
          self.observe_index(hints, owner, field);
        }
        if self.indexed_item(owner, field) {
          if !hints.receiver || !matches!(**owner, Reg(0) | RetainedLocal(0)) {
            self.argument(hints.node, owner, "items");
          }
          self.input_role(owner, "items");
        }
        if hints.readable
          && matches!(**field, Reg(r) | RetainedLocal(r) if hints.node.parameter_names.unchanged.contains(r))
        {
          self.argument(hints.node, owner, "tbl");
          self.argument(hints.node, field, "key");
        }
        self.expression(hints, owner);
        self.expression(hints, field);
      }
      // In a condition both sides of a short-circuit operation are
      // tested. In a value context either side can supply the result.
      Binary("and" | "or", left, right, _) if usage == CallResult::Tested => {
        self.inspect_value(hints, left, usage);
        self.inspect_value(hints, right, usage);
      }
      Unary(UnaryOp::Not | UnaryOp::MaterializedNot, arg) => {
        self.inspect_value(hints, arg, CallResult::Tested)
      }
      SingleResult(arg) => self.inspect_value(hints, arg, usage),
      Binary(op, left, right, _) => {
        if hints.readable && matches!(*op, "==" | "~=") {
          self.comparison(hints.node, left, right);
          self.comparison(hints.node, right, left);
        }
        self.expression(hints, left);
        self.expression(hints, right);
      }
      Unary(_, arg) | Spread(arg) | RetainedInitializer(arg) => self.expression(hints, arg),
      Table { fields, .. } => {
        for (k, v) in fields {
          if let Some(k) = k {
            self.store(hints, k, v);
            self.expression(hints, k);
          }
          self.expression(hints, v);
        }
      }
      _ => {}
    }
  }

  // In row.id == id the field can describe the input on the other
  // side of the comparison. A bound such as row.id < limit cannot.
  fn comparison(&mut self, node: &'a Node, field: &Expr, input: &Expr) {
    let (Field(owner, k), Some(r)) = (field, parameter(node, input)) else {
      return;
    };
    if !matches!(**owner, Reg(base) | RetainedLocal(base) if base != r) {
      return;
    }
    self.field_input(node, k, r);
  }

  fn field_input(&mut self, node: &'a Node, field: &Expr, r: usize) {
    if let Some(name) = key(node, field) {
      suggest(&mut self.uses.field_inputs, r, name);
    }
  }

  fn store(&mut self, hints: &Hints<'a, '_>, field: &Expr, value: &Expr) {
    if !hints.readable {
      return;
    }
    if let Some(r) = defaulted_input(hints.node, field, value) {
      self.field_input(hints.node, field, r);
    }
    if let Reg(r) | RetainedLocal(r) = value {
      if let Some(name) = key(hints.node, field).filter(|name| *name != "_") {
        let binding = self.binding(*r);
        if self
          .bindings
          .get(&binding)
          .is_some_and(|writes| writes.single_value)
        {
          suggest(&mut self.uses.fields, binding, name.to_owned());
        }
      }
    }
    if matches!(field, Reg(_) | RetainedLocal(_)) {
      self.argument(hints.node, field, "key");
      self.argument(hints.node, value, "value");
    }
  }

  // A direct call can describe a private local, even when it was
  // initialized with an empty table. An append and a concatenation
  // agree on the sequence role, with the latter suggesting "parts".
  fn arguments<'e>(
    &mut self,
    node: &Node,
    args: impl Iterator<Item = &'e Expr>,
    roles: &[&'static str],
  ) {
    for (arg, &role) in args.zip(roles) {
      self.argument(node, arg, if role == "parts" { "items" } else { role });
      self.input_role(arg, role);
    }
  }

  fn input_role(&mut self, arg: &Expr, role: &'static str) {
    let (Reg(slot) | RetainedLocal(slot)) = *arg else {
      return;
    };
    let joined = role == "parts";
    let role = if joined { "items" } else { role };
    let binding = self.binding(slot);
    if self
      .bindings
      .get(&binding)
      .is_some_and(|writes| writes.single_value)
    {
      suggest(&mut self.uses.inputs, binding, role);
      if joined {
        self.uses.joined.insert(binding);
      }
    }
  }

  fn argument(&mut self, node: &Node, arg: &Expr, role: &'static str) {
    if let Some(r) = parameter(node, arg) {
      suggest(&mut self.uses.parameters, r, role);
    }
  }
}

// A direct field store and a constructor can both use a default such
// as timeout = input or 30. Two alternative inputs may differ in role.
fn defaulted_input(node: &Node, field: &Expr, value: &Expr) -> Option<usize> {
  let Binary("or", first, fallback, _) = value else {
    return None;
  };
  match fallback.as_ref() {
    K(_) | Bool(_) | Nil | Table { .. } => {}
    Field(_, k) if k.as_ref() == field => {}
    _ => return None,
  }
  parameter(node, first)
}

fn parameter(node: &Node, arg: &Expr) -> Option<usize> {
  match *arg {
    Reg(r) | RetainedLocal(r) if node.parameter_names.roles.contains(r) => Some(r),
    _ => None,
  }
}

// A write at the next position of the same sequence is the other
// common Lua spelling of table.insert(sequence, value).
fn appends(node: &Node, owner: &Expr, index: &Expr) -> bool {
  let Binary("+", left, right, _) = index else {
    return false;
  };
  let (table, k) = match (left.as_ref(), right.as_ref()) {
    (Unary(UnaryOp::Length, table), K(k)) | (K(k), Unary(UnaryOp::Length, table)) => (table, k),
    _ => return false,
  };
  if !matches!((owner, table.as_ref()), (Reg(x) | RetainedLocal(x), Reg(y) | RetainedLocal(y)) if x == y)
  {
    return false;
  }
  super::updates::number(node, *k, 1)
}
