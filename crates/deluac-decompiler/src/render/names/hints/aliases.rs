//! Recover stable references to globals and their fields across closure boundaries.
use crate::ir::{global_name, Capture, Expr, Node, Stmt};
use crate::registers::{slot, Registers};
use crate::render::key;
use std::collections::HashMap;
use std::rc::Rc;
use Expr::*;

fn assignments(body: &[Stmt], mut record: impl FnMut(usize, Option<&Expr>)) {
  Stmt::visit(body, |stmt| match stmt {
    Stmt::Set(to, values) => {
      for (i, dst) in to.iter().enumerate() {
        if let Reg(r) | RetainedLocal(r) = *dst {
          record(r, values.get(i));
        }
      }
    }
    Stmt::For(r, ..) => record(*r, None),
    Stmt::Each(r, count, ..) => {
      for r in *r..r + count {
        record(r, None);
      }
    }
    _ => {}
  });
}

type Symbol = (Rc<str>, Rc<str>);

#[derive(Default)]
pub(in crate::render) struct Aliases {
  locals: HashMap<usize, Symbol>,
  upvalues: HashMap<usize, Symbol>,
}

impl Aliases {
  pub(super) fn collect(node: &Node, body: &[Stmt], parent: Option<(&Self, &[Capture])>) -> Self {
    let mut aliases = Self::default();
    if let Some((outer, captures)) = parent {
      for (i, capture) in captures.iter().enumerate() {
        let source = match capture {
          Capture::Local(r) => outer.locals.get(r),
          Capture::Up(r) => outer.upvalues.get(r),
        };
        if let Some(name) = source {
          aliases.upvalues.insert(i, name.clone());
        }
      }
    }

    // Learn which registers have an unambiguous definition before
    // following copies. A later reassignment can invalidate an earlier
    // alias, including one used through another local or a closure.
    let mut seen = Registers::EMPTY;
    let mut unstable =
      node.written_captures | node.cells | Registers::below(node.f.signature.parameters.into());
    assignments(body, |r, _| {
      unstable |= seen & slot(r);
      seen |= slot(r);
    });
    assignments(body, |r, source| {
      if unstable.contains(r) {
        return;
      }
      if let Some((table, name)) = source.and_then(|e| aliases.symbol(node, e)) {
        let symbol = (Rc::from(table), Rc::from(name));
        aliases.locals.insert(r, symbol);
      }
    });
    aliases
  }

  pub(super) fn for_children(mut self, node: &Node) -> Option<Rc<Self>> {
    if node.children.is_empty() {
      return None;
    }
    self.locals.retain(|r, _| node.captured.contains(*r));
    (!self.locals.is_empty() || !self.upvalues.is_empty()).then(|| Rc::new(self))
  }

  pub(super) fn callee_name(&self, slot: usize) -> Option<&str> {
    self.locals.get(&slot).map(|(_, name)| name.as_ref())
  }

  pub(super) fn library_name(&self, slot: usize) -> Option<&'static str> {
    let (table, name) = self.locals.get(&slot)?;
    if !table.is_empty() {
      return None;
    }
    match name.as_ref() {
      "string" => Some("stringLib"),
      "table" => Some("tableLib"),
      "math" => Some("mathLib"),
      "io" => Some("ioLib"),
      "os" => Some("osLib"),
      "debug" => Some("debugLib"),
      "utf8" => Some("utf8Lib"),
      "coroutine" => Some("coroutineLib"),
      "package" => Some("packageLib"),
      "require" => Some("loadModule"),
      _ => None,
    }
  }

  fn alias(&self, expr: &Expr) -> Option<(&str, &str)> {
    let (table, name) = match expr {
      Reg(r) | RetainedLocal(r) => self.locals.get(r)?,
      Up(r) | TableUpvalue(r) => self.upvalues.get(r)?,
      _ => return None,
    };
    Some((table, name))
  }

  pub(super) fn symbol<'a>(&'a self, node: &'a Node, expr: &Expr) -> Option<(&'a str, &'a str)> {
    match expr {
      Global(k) => Some(("", global_name(node.f, *k)?)),
      Field(owner, k) => {
        let table = match owner.as_ref() {
          Global(k) => global_name(node.f, *k)?,
          e => {
            let ("", name) = self.alias(e)? else {
              return None;
            };
            name
          }
        };
        Some((table, key(node, k)?))
      }
      _ => self.alias(expr),
    }
  }
}
