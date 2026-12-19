//! Naming evidence from how a binding is used in the simplified body.
use super::{library, Assignments, Binding, Hints};
use crate::func::Constant;
use crate::ir::{Expr, Node, Stmt, UnaryOp};
use crate::registers::{slot, Registers};
use crate::render::key;
use std::collections::{HashMap, HashSet};
use Expr::*;

#[derive(Default)]
pub(super) struct Uses<'a> {
  field_inputs: HashMap<usize, Option<&'a str>>,
  inputs: HashMap<Binding, Option<&'static str>>,
  joined: HashSet<Binding>,
  pub called: HashSet<Binding>,
  callbacks: Registers,
  pub fields: HashMap<Binding, Option<String>>,
  pub parameters: HashMap<usize, Option<&'static str>>,
}

impl Uses<'_> {
  // Name a single callback only when there are no competing roles.
  pub(super) fn callback(&self) -> Option<usize> {
    let r = self.callbacks.iter().next()?;
    (self.callbacks.count() == 1 && !self.parameters.contains_key(&r)).then_some(r)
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
  ) -> Option<(Binding, Binding)> {
    let owner = match bounds {
      [Unary(UnaryOp::Length, _), Unary(UnaryOp::Length, _), ..] => return None,
      [_, Unary(UnaryOp::Length, owner), ..] | [Unary(UnaryOp::Length, owner), _, ..] => owner,
      _ => return None,
    };
    let (Reg(list) | RetainedLocal(list)) = **owner else {
      return None;
    };
    let pair = slot(list) | slot(index);
    let reassigned = |stmt: &Stmt| match stmt {
      Stmt::Set(to, _) => to
        .iter()
        .any(|dst| matches!(dst, Reg(r) | RetainedLocal(r) if pair.contains(*r))),
      _ => false,
    };
    if (node.written_captures | node.cells) & pair != Registers::EMPTY
      || Stmt::any_in(body, reassigned)
    {
      return None;
    }
    Some((self.binding(list), self.binding(index)))
  }

  pub(super) fn indexed_item(&self, owner: &Expr, key: &Expr) -> bool {
    if self.traversals.is_empty() {
      return false;
    }
    let (Reg(list) | RetainedLocal(list), Reg(index) | RetainedLocal(index)) = (owner, key) else {
      return false;
    };
    self
      .traversals
      .contains(&(self.binding(*list), self.binding(*index)))
  }

  pub(super) fn inspect_reads(&mut self, hints: &Hints<'a, '_>, stmt: &Stmt) {
    match stmt {
      Stmt::Set(dst, values) => {
        for (i, target) in dst.iter().enumerate() {
          if let Field(owner, field) = target {
            let value = values.get(i);
            if hints.readable {
              self.member(hints, owner, field, value);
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
      Stmt::Call { expression, .. } => {
        // A statement discards the result. A call inside an expression
        // could instead be a factory, a predicate or an iterator.
        if let (true, Call(callee, ..)) = (hints.readable, expression) {
          if let Some(r) = parameter(hints.node, callee) {
            self.uses.callbacks |= slot(r);
          }
        }
        self.expression(hints, expression);
      }
      Stmt::Return { values, .. }
      | Stmt::List(_, _, values)
      | Stmt::For(_, values, ..)
      | Stmt::Each(_, _, values, ..) => self.expressions(hints, values),
      Stmt::If(c, ..) | Stmt::While(_, c, ..) | Stmt::Repeat(_, c, ..) => self.expression(hints, c),
      Stmt::ElseIf(arms, _) => {
        for (c, _) in arms {
          self.expression(hints, c);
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
    match e {
      Call(f, args, _) => {
        if let Reg(slot) | RetainedLocal(slot) = **f {
          self.uses.called.insert(self.binding(slot));
        }
        if hints.readable {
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
      Binary(op, left, right, _) => {
        if hints.readable && matches!(*op, "==" | "~=") {
          self.comparison(hints.node, left, right);
          self.comparison(hints.node, right, left);
        }
        self.expression(hints, left);
        self.expression(hints, right);
      }
      Unary(_, arg) | Spread(arg) | SingleResult(arg) | RetainedInitializer(arg) => {
        self.expression(hints, arg)
      }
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
  match node.f.constants.get(*k) {
    Some(Constant::Integer(1)) => true,
    Some(Constant::Number(bits)) => {
      *bits
        == if node.f.number == 4 {
          u64::from(1.0_f32.to_bits())
        } else {
          1.0_f64.to_bits()
        }
    }
    _ => false,
  }
}
