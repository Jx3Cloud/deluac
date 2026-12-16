//! Naming evidence from how a binding is used in the simplified body.
use super::{Assignments, Binding, Hints};
use crate::ir::{global_name, Expr, Node, Stmt};
use crate::render::key;
use std::collections::{HashMap, HashSet};
use Expr::*;

#[derive(Default)]
pub(super) struct Uses {
  pub called: HashSet<Binding>,
  pub fields: HashMap<Binding, Option<String>>,
  pub parameters: HashMap<usize, Option<&'static str>>,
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
          let roles = library_arguments(hints.node, f, args);
          for (arg, role) in args.iter().zip(roles) {
            self.argument(hints.node, arg, role);
          }
        }
        self.expression(hints, f);
        self.expressions(hints, args);
      }
      Method(receiver, name, args, _) => {
        if hints.readable {
          self.method_call(receiver, name);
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

  fn argument(&mut self, node: &Node, arg: &Expr, role: &'static str) {
    if let Reg(r) | RetainedLocal(r) = arg {
      if node.stable_parameters.contains(*r) {
        suggest(&mut self.uses.parameters, *r, role);
      }
    }
  }
}

// Require a direct standard-library global. The same method or field
// name on another table says nothing about its argument convention.
fn library_arguments(n: &Node, f: &Expr, args: &[Expr]) -> &'static [&'static str] {
  let global = |k| global_name(n.f, k);
  match f {
    Global(k) => match global(*k) {
      Some("pairs") => &["tbl"],
      Some("next") => &["tbl", "key"],
      Some("ipairs") => &["items"],
      Some("rawget") => &["tbl", "key"],
      Some("rawset") => &["tbl", "key", "value"],
      Some("setmetatable") => &["tbl", "mt"],
      Some("pcall") => &["fn"],
      Some("xpcall") => &["fn", "handler"],
      Some("require") => &["module"],
      Some("dofile" | "loadfile") => &["path"],
      Some("unpack") => &["items", "start", "finish"],
      _ => &[],
    },
    Field(owner, k) => {
      let Global(table) = **owner else { return &[] };
      match (global(table), key(n, k)) {
        (Some("io"), Some("open")) => &["path", "mode"],
        (Some("io"), Some("lines")) => &["path"],
        (Some("table"), Some("insert")) => match args {
          [.., Spread(_)] => &["items"],
          [_, _] => &["items", "value"],
          [_, _, _] => &["items", "index", "value"],
          _ => &[],
        },
        (Some("table"), Some("remove")) => &["items", "index"],
        (Some("table"), Some("concat")) => &["items", "separator", "start", "finish"],
        (Some("table"), Some("sort")) => &["items", "compare"],
        (Some("table"), Some("unpack")) => &["items", "start", "finish"],
        (Some("string"), Some("find")) => &["text", "pattern", "init", "plain"],
        (Some("string"), Some("match")) => &["text", "pattern", "init"],
        (Some("string"), Some("gmatch")) => &["text", "pattern"],
        (Some("string"), Some("gsub")) => &["text", "pattern", "replacement", "limit"],
        (Some("string"), Some("sub" | "byte")) => &["text", "start", "finish"],
        (Some("string"), Some("len" | "lower" | "upper" | "reverse")) => &["text"],
        (Some("string"), Some("format")) => &["format"],
        _ => &[],
      }
    }
    _ => &[],
  }
}
