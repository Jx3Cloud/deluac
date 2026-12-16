//! Use a name only when all surviving assignments to the slot agree.

use super::AnalyzeCalleeReads;
use crate::dialect::constant_text;
use crate::ir::{global_name, Expr, Node, Stmt, UnaryOp};
use crate::pass::Analyze;
use crate::registers::Registers;
use crate::render::key;
use std::collections::{HashMap, HashSet};
use Expr::*;

#[derive(PartialEq)]
enum Hint {
  Name(String),
  Import(String),
}

impl Hint {
  fn short(&self) -> &str {
    match self {
      Self::Name(name) => name,
      Self::Import(path) => path.rsplit(['.', '/']).next().unwrap_or(path),
    }
  }
}

pub(in crate::render) fn infer(
  node: &Node,
  body: &[Stmt],
  reserved: &HashSet<String>,
) -> HashMap<usize, String> {
  let mut hints = HashMap::new();
  let mut record = |r, hint: Option<Hint>| {
    hints
      .entry(r)
      .and_modify(|old| {
        if *old != hint {
          *old = None;
        }
      })
      .or_insert(hint);
  };
  let readable = node.readable_syntax() && node.f.locals.is_empty();
  let names = Hints {
    node,
    readable,
    callees: AnalyzeCalleeReads.analyze(body),
    exports: if readable && node.f.id == 0 {
      exported_table(node, body)
    } else {
      None
    },
  };
  Stmt::visit(body, |stmt| match stmt {
    Stmt::Set(to, values) => {
      for (i, lhs) in to.iter().enumerate() {
        if let Reg(r) | RetainedLocal(r) = lhs {
          record(*r, names.result(*r, values, i));
        }
      }
    }
    // Readable loops allocate their index at the loop itself.
    Stmt::For(r, ..) => record(
      *r,
      (!node.readable_syntax()).then(|| Hint::Name("index".into())),
    ),
    Stmt::Each(r, count, ..) => {
      for i in *r..r + count {
        record(i, None);
      }
    }
    _ => {}
  });
  // Keep the distinguishing parent of two imports such as net.client
  // and db.client. The usual lexical allocator handles remaining clashes.
  let mut seen = HashSet::new();
  let mut repeated = HashSet::new();
  for hint in hints.values().flatten() {
    if !seen.insert(hint.short()) {
      repeated.insert(hint.short());
    }
  }
  let mut names = HashMap::new();
  for (&r, hint) in &hints {
    let Some(hint) = hint else { continue };
    let base = hint.short();
    let mut name = base.to_owned();
    if let Hint::Import(path) = hint {
      if repeated.contains(base) || reserved.contains(base) {
        if let Some(parent) = path.rsplit(['.', '/']).nth(1).filter(|s| !s.is_empty()) {
          let qualified = format!("{parent}_{base}");
          if node.f.language.can_bind(&qualified) {
            name = qualified;
          }
        }
      }
    }
    names.insert(r, name);
  }
  names
}

struct Hints<'a, 'f> {
  node: &'a Node<'f>,
  readable: bool,
  callees: Registers,
  exports: Option<usize>,
}

impl Hints<'_, '_> {
  fn result(&self, r: usize, values: &[Expr], position: usize) -> Option<Hint> {
    // Only the last RHS can supply additional results. Parentheses
    // or a non-call operand never imply a name for a later slot.
    let index = position.min(values.len().checked_sub(1)?);
    let result = position - index;
    let source = &values[index];
    if self.readable {
      if let Call(f, args, _) = source {
        if let Some(name) = self.call(f, args, result) {
          return Some(name);
        }
      }
    }
    if result != 0 {
      return None;
    }
    let node = self.node;
    let getter = |name: &str| call_result_name(name, self.readable);
    match source {
      Call(f, _, _) => match f.as_ref() {
        Global(k) => getter(global_name(node.f, *k)?),
        Field(_, k) => getter(key(node, k)?),
        _ => None,
      },
      Method(_, name, _, _) => getter(name),
      Field(_, k) => key(node, k).map(str::to_owned),
      Global(k) if self.callees.contains(r) => global_name(node.f, *k).map(lower_initial_word),
      Table { .. } if self.exports == Some(r) => Some("exports".into()),
      Unary(UnaryOp::Length, _) if self.readable => Some("length".into()),
      Binary("or", first, fallback, _) if self.readable => {
        let Field(_, k) = first.as_ref() else {
          return None;
        };
        let name = key(node, k)?;
        match fallback.as_ref() {
          K(_) | Bool(_) | Nil | Table { .. } => Some(name.into()),
          Field(_, other) if key(node, other) == Some(name) => Some(name.into()),
          _ => None,
        }
      }
      _ => None,
    }
    .map(Hint::Name)
  }

  fn call(&self, f: &Expr, args: &[Expr], result: usize) -> Option<Hint> {
    let global = |k| global_name(self.node.f, k);
    match f {
      Global(k) => match (global(*k)?, result, args) {
        ("require", 0, [K(path)]) => self.module(*path),
        ("pcall" | "xpcall", 0, _) => Some(Hint::Name("ok".into())),
        ("pcall", 1, [Global(load), K(path)]) if global(*load) == Some("require") => {
          self.module(*path)
        }
        ("pcall" | "xpcall", 1, _) => Some(Hint::Name("result".into())),
        _ => None,
      },
      Field(owner, k) => {
        let Global(table) = **owner else { return None };
        let roles = match (global(table)?, key(self.node, k)?) {
          ("io", "open") => ["file", "err"],
          ("string", "find") => ["start", "finish"],
          _ => return None,
        };
        roles.get(result).map(|s| Hint::Name((*s).into()))
      }
      _ => None,
    }
  }

  fn module(&self, index: usize) -> Option<Hint> {
    let path = constant_text(self.node.f.constants.get(index)?.as_string()?)?;
    if !path
      .bytes()
      .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'/' | b'-'))
    {
      return None;
    }
    let hint = Hint::Import(path.replace('-', "_"));
    let name = hint.short();
    (name != "_" && self.node.f.language.can_bind(name)).then_some(hint)
  }
}

// A top-level return alone is weak evidence. Also require that this
// table receives a named function, either in its initializer or later.
fn exported_table(node: &Node, mut body: &[Stmt]) -> Option<usize> {
  let all = body;
  while let Some(Stmt::Locals(_, inner, _)) = body.last() {
    body = inner;
  }
  let Stmt::Return { values, .. } = body.last()? else {
    return None;
  };
  let [Reg(r) | RetainedLocal(r)] = values.as_slice() else {
    return None;
  };
  Stmt::any_in(all, |stmt| {
    let Stmt::Set(to, values) = stmt else {
      return false;
    };
    to.iter()
      .zip(values)
      .any(|(target, value)| match (target, value) {
        (Field(owner, k), Closure { .. }) => {
          matches!(**owner, Reg(i) | RetainedLocal(i) if i == *r) && key(node, k).is_some()
        }
        (Reg(i) | RetainedLocal(i), Table { fields, .. }) if i == r => {
          fields.iter().any(|(k, v)| {
            matches!(v, Closure { .. }) && k.as_ref().and_then(|field| key(node, field)).is_some()
          })
        }
        _ => false,
      })
  })
  .then_some(*r)
}

pub(in crate::render) fn iterator_roles(
  n: &Node,
  iter: &[Expr],
  count: usize,
) -> &'static [&'static str] {
  match iter {
    [Global(k), _, ..] if n.readable_syntax() && global_name(n.f, *k) == Some("next") => {
      &["key", "value"]
    }
    [Spread(call)] => match call.as_ref() {
      Call(func, args, _) => match func.as_ref() {
        Global(k) => match global_name(n.f, *k) {
          Some("ipairs") => &["index", "item"],
          Some("pairs") => &["key", "value"],
          _ => &[],
        },
        Field(owner, k) if n.readable_syntax() && count == 1 => {
          let Global(table) = **owner else { return &[] };
          match (global_name(n.f, table), key(n, k)) {
            (Some("io"), Some("lines")) if args.len() <= 1 => &["line"],
            (Some("string"), Some("gmatch")) => &["match"],
            _ => &[],
          }
        }
        _ => &[],
      },
      Method(_, name, args, _)
        if n.readable_syntax() && count == 1 && name == "lines" && args.is_empty() =>
      {
        &["line"]
      }
      _ => &[],
    },
    _ => &[],
  }
}

fn accessor(name: &str) -> Option<String> {
  if let Some(suffix) = name.strip_prefix("get_") {
    return Some(suffix.to_owned());
  }
  if let Some(suffix) = name.strip_prefix("get") {
    return suffix
      .as_bytes()
      .first()
      .is_some_and(u8::is_ascii_uppercase)
      .then(|| lower_initial_word(suffix));
  }
  ["is", "has", "can"]
    .iter()
    .any(|verb| {
      name
        .strip_prefix(verb)
        .and_then(|s| s.as_bytes().first())
        .is_some_and(|c| *c == b'_' || c.is_ascii_uppercase())
    })
    .then(|| name.to_owned())
}

fn call_result_name(name: &str, readable: bool) -> Option<String> {
  if readable {
    if let Some(label) = accessor(name) {
      return Some(label);
    }
  }
  // Keep the verb in prefixed predicate names such as UI_IsDrawerOpen.
  let (namespace, predicate) = name.split_once('_').unwrap_or(("", name));
  if namespace.bytes().all(|b| b.is_ascii_uppercase())
    && !name.starts_with('_')
    && ["Is", "Has", "Can"].iter().any(|verb| {
      predicate
        .strip_prefix(verb)
        .and_then(|s| s.as_bytes().first())
        .is_some_and(u8::is_ascii_uppercase)
    })
  {
    return Some(if namespace.is_empty() {
      format!("{}{}", predicate[..1].to_ascii_lowercase(), &predicate[1..])
    } else {
      format!("{}{predicate}", namespace.to_ascii_lowercase())
    });
  }
  let suffix = name.strip_prefix("Get")?;
  suffix
    .as_bytes()
    .first()
    .filter(|c| c.is_ascii_uppercase())?;
  Some(lower_initial_word(suffix))
}
fn lower_initial_word(name: &str) -> String {
  let capitals = name.bytes().take_while(u8::is_ascii_uppercase).count();
  let word = if capitals > 1
    && name
      .as_bytes()
      .get(capitals)
      .is_some_and(u8::is_ascii_lowercase)
  {
    capitals - 1
  } else {
    capitals
  };
  format!("{}{}", name[..word].to_ascii_lowercase(), &name[word..])
}
