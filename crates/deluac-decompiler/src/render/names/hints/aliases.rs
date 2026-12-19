//! Follow stable library symbols and string receivers across closure boundaries.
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

// A field of an arbitrary receiver can supply an accessor name.
// Only a known owner can supply a library signature.
#[derive(Clone)]
struct Alias {
  // The empty name identifies a global. None means the table is unknown.
  table: Option<Rc<str>>,
  name: Rc<str>,
}

#[derive(Default)]
pub(in crate::render) struct Aliases {
  locals: HashMap<usize, Alias>,
  upvalues: HashMap<usize, Alias>,
  strings: Registers,
  captured_strings: Registers,
  // Initially direct global aliases, narrowed before entering the scope.
  pub(in crate::render) global_aliases: Registers,
}

impl Alias {
  fn global(&self) -> Option<&str> {
    self.table.as_deref()?.is_empty().then_some(&self.name)
  }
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
        let text = match capture {
          Capture::Local(r) => outer.strings.contains(*r),
          Capture::Up(r) => outer.captured_strings.contains(*r),
        };
        if text {
          aliases.captured_strings |= slot(i);
        }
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
      if let Some(alias) = source.and_then(|e| aliases.definition(node, e)) {
        if matches!(source, Some(Global(_))) && !node.has_checked_globals {
          aliases.global_aliases |= slot(r);
        }
        aliases.locals.insert(r, alias);
      } else if source.is_some_and(|e| aliases.is_text(node, e)) {
        aliases.strings |= slot(r);
      }
    });
    aliases
  }

  // Admit only a single global reference in the lexical subtree.
  // A more specific field, import or library role still takes priority.
  pub(super) fn declaration_aliases(
    &self,
    node: &Node,
    singles: &HashMap<&str, bool>,
    names: &super::Inferred,
  ) -> Registers {
    let mut result = Registers::EMPTY;
    for r in self.global_aliases.iter() {
      let name = self.locals[&r].name.as_ref();
      if singles.get(name) == Some(&true)
        && !node
          .children
          .iter()
          .any(|child| child.globals.contains(name))
        && names.defaults.get(&r).is_none_or(|likely| likely == name)
        && !names.locals.keys().any(|&(_, slot)| slot == r)
      {
        result |= slot(r);
      }
    }
    result
  }

  // A loop header or an inline declaration can use an uncaptured alias.
  pub(super) fn for_scope(
    mut self,
    node: &Node,
    has_iterators: bool,
    globals: Registers,
  ) -> Option<Rc<Self>> {
    self.global_aliases = globals;
    if !has_iterators {
      if node.children.is_empty() && globals == Registers::EMPTY {
        return None;
      }
      self
        .locals
        .retain(|r, _| (globals | node.captured).contains(*r));
      self.strings &= node.captured;
    }
    (!self.locals.is_empty()
      || !self.upvalues.is_empty()
      || self.strings != Registers::EMPTY
      || self.captured_strings != Registers::EMPTY)
      .then(|| Rc::new(self))
  }

  // Only the first result of a call can reach this check. A capture
  // from match can be a number, and concatenation can call __concat.
  pub(super) fn is_text(&self, node: &Node, e: &Expr) -> bool {
    match e {
      K(k) => node
        .f
        .constants
        .get(*k)
        .and_then(|c| c.as_string())
        .is_some(),
      Reg(r) | RetainedLocal(r) => self.strings.contains(*r),
      Up(i) | TableUpvalue(i) => self.captured_strings.contains(*i),
      Spread(v) | SingleResult(v) | RetainedInitializer(v) => self.is_text(node, v),
      Call(f, args, _) => match self.symbol(node, f) {
        Some(("", "assert")) => args.first().is_some_and(|v| self.is_text(node, v)),
        Some(
          ("", "tostring" | "type") | ("table", "concat") | ("string", "char" | "dump" | "pack"),
        ) => true,
        Some(("string", name)) => super::library::returns_string(name),
        _ => false,
      },
      Method(owner, name, _, _) => {
        super::library::returns_string(name) && self.is_text(node, owner)
      }
      _ => false,
    }
  }

  pub(super) fn callee_name(&self, callee: &Expr) -> Option<&str> {
    Some(&self.alias(callee)?.name)
  }

  pub(super) fn library_name(&self, slot: usize) -> Option<&'static str> {
    match self.locals.get(&slot)?.global()? {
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

  fn alias(&self, expr: &Expr) -> Option<&Alias> {
    match expr {
      Reg(r) | RetainedLocal(r) => self.locals.get(r),
      Up(r) | TableUpvalue(r) => self.upvalues.get(r),
      _ => None,
    }
  }

  fn definition(&self, node: &Node, expr: &Expr) -> Option<Alias> {
    let (table, name) = match expr {
      Global(k) => (Some(""), global_name(node.f, *k)?),
      Field(owner, k) => (self.table_name(node, owner), key(node, k)?),
      _ => return self.alias(expr).cloned(),
    };
    Some(Alias {
      table: table.map(Rc::from),
      name: Rc::from(name),
    })
  }

  fn table_name<'a>(&'a self, node: &'a Node, owner: &Expr) -> Option<&'a str> {
    match owner {
      Global(k) => global_name(node.f, *k),
      _ => self.alias(owner)?.global(),
    }
  }

  pub(super) fn symbol<'a>(&'a self, node: &'a Node, expr: &Expr) -> Option<(&'a str, &'a str)> {
    match expr {
      Global(k) => Some(("", global_name(node.f, *k)?)),
      Field(owner, k) => Some((self.table_name(node, owner)?, key(node, k)?)),
      _ => {
        let alias = self.alias(expr)?;
        Some((alias.table.as_deref()?, &alias.name))
      }
    }
  }
}
