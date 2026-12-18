//! Naming evidence from how a binding is used in the simplified body.
use super::{library, Assignments, Binding, Hints};
use crate::func::Constant;
use crate::ir::{Expr, Node, Stmt, UnaryOp};
use crate::render::key;
use std::collections::{HashMap, HashSet};
use Expr::*;

#[derive(Default)]
pub(super) struct Uses {
  inputs: HashMap<Binding, Option<&'static str>>,
  joined: HashSet<Binding>,
  pub called: HashSet<Binding>,
  pub fields: HashMap<Binding, Option<String>>,
  pub parameters: HashMap<usize, Option<&'static str>>,
}

impl Uses {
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
      Stmt::Call { expression, .. } => self.expression(hints, expression),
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

  fn expressions(&mut self, hints: &Hints, values: &[Expr]) {
    for value in values {
      self.expression(hints, value);
    }
  }

  fn expression(&mut self, hints: &Hints, e: &Expr) {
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
          let roles = library::method(hints, receiver, name).inputs;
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
        if hints.readable
          && matches!(**field, Reg(r) | RetainedLocal(r) if hints.node.stable_parameters.contains(r))
        {
          self.argument(hints.node, owner, "tbl");
          self.argument(hints.node, field, "key");
        }
        self.expression(hints, owner);
        self.expression(hints, field);
      }
      Binary(_, left, right, _) => {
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

  fn store(&mut self, hints: &Hints, field: &Expr, value: &Expr) {
    if !hints.readable {
      return;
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
    if let Reg(r) | RetainedLocal(r) = arg {
      if node.stable_parameters.contains(*r) {
        suggest(&mut self.uses.parameters, *r, role);
      }
    }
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
