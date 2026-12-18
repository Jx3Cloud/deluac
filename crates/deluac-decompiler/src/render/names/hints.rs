//! Use a name only when all surviving assignments to a binding agree.

mod aliases;
mod functions;
mod library;
mod receivers;
mod usage;

pub(in crate::render) use aliases::Aliases;

use crate::dialect::constant_text;
use crate::func::Constant;
use crate::ir::{global_name, Capture, Expr, Node, Stmt, UnaryOp};
use crate::registers::Registers;
use crate::render::key;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use usage::Uses;
use Expr::*;

#[derive(PartialEq)]
enum Hint {
  Name(String),
  Import(String),
  Function(usize),
  Result(&'static str),
}

impl Hint {
  fn explicit(&self) -> Option<&str> {
    match self {
      Self::Name(name) => Some(name),
      Self::Import(path) => path.rsplit(['.', '/']).next(),
      Self::Function(_) | Self::Result(_) => None,
    }
  }
}

#[derive(Default)]
pub(in crate::render) struct Inferred {
  pub defaults: HashMap<usize, String>,
  pub locals: HashMap<(*const Stmt, usize), String>,
  pub receivers: HashSet<usize>,
  pub priority: NamePriority,
  pub aliases: Option<Rc<Aliases>>,
}

// Suffixes are chosen only when the lexical allocator knows which
// names are in scope. A role cannot take a name claimed by a field
// or import, including one declared later in the same function.
#[derive(Default)]
pub(in crate::render) struct NamePriority {
  roles: HashSet<Binding>,
  claimed: HashSet<String>,
}

impl NamePriority {
  pub(in crate::render) fn allows(
    &self,
    owner: Option<*const Stmt>,
    slot: usize,
    name: &str,
  ) -> bool {
    self.roles.is_empty()
      || !self.roles.contains(&Binding { owner, slot })
      || !self.claimed.contains(name)
  }
}

// Each nested Locals block creates fresh bindings. Its first statement
// identifies the scope even after the original writes have been folded.
// These pointers are only keys for the duration of this render.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Binding {
  owner: Option<*const Stmt>,
  slot: usize,
}

struct Assignment {
  first: *const Stmt,
  hint: Option<Hint>,
  requires_call: bool,
  single_value: bool,
  builds_text: bool,
}

#[derive(Default)]
struct Assignments<'a> {
  scopes: Vec<(Registers, *const Stmt)>,
  scoped: Registers,
  bindings: HashMap<Binding, Assignment>,
  uses: Uses<'a>,
  owners: receivers::Owners<'a>,
  // The measured sequence and the numeric index of each active loop.
  traversals: Vec<(Binding, Binding)>,
}

impl<'a> Assignments<'a> {
  fn binding(&self, r: usize) -> Binding {
    let owner = self
      .scopes
      .iter()
      .rev()
      .find_map(|(slots, start)| slots.contains(r).then_some(*start));
    Binding { owner, slot: r }
  }

  fn record(
    &mut self,
    names: &Hints<'_, '_>,
    stmt: &Stmt,
    r: usize,
    hint: Option<Hint>,
    source: Option<&Expr>,
  ) {
    let binding = self.binding(r);
    let requires_call = matches!(source, Some(Global(_)));
    self
      .bindings
      .entry(binding)
      .and_modify(|writes| {
        writes.requires_call |= requires_call;
        writes.single_value = false;
        writes.builds_text =
          writes.builds_text && source.is_some_and(|value| extends_text(value, r));
        let update = names.readable
          && !names.node.written_captures.contains(r)
          && matches!(writes.hint, Some(Hint::Name(_)))
          && hint.is_none()
          && source.is_some_and(|value| updates_binding(value, r));
        if !update && writes.hint != hint {
          writes.hint = None;
        }
      })
      .or_insert_with(|| Assignment {
        first: std::ptr::from_ref(stmt),
        hint,
        requires_call,
        single_value: source.is_some(),
        builds_text: names.readable
          && !names.node.written_captures.contains(r)
          && source.is_some_and(|value| names.aliases.is_text(names.node, value)),
      });
  }

  fn collect(&mut self, names: &Hints<'a, '_>, body: &[Stmt]) {
    for stmt in body {
      self.inspect_reads(names, stmt);
      match stmt {
        Stmt::Set(to, values) => {
          for (i, lhs) in to.iter().enumerate() {
            if let Reg(r) | RetainedLocal(r) = lhs {
              let source = values.get(i);
              let hint = names.result(*r, values, i).or_else(|| match source {
                Some(Field(owner, key)) if self.indexed_item(owner, key) => {
                  Some(Hint::Result("item"))
                }
                _ => None,
              });
              self.record(names, stmt, *r, hint, source);
            }
          }
        }
        Stmt::Locals(slots, block, _) => {
          let Some(first) = block.first() else { continue };
          if names.readable {
            self.scoped |= *slots;
            self.scopes.push((*slots, std::ptr::from_ref(first)));
          }
          self.collect(names, block);
          if names.readable {
            self.scopes.pop();
          }
        }
        // Readable loops allocate their index at the loop itself.
        Stmt::For(r, bounds, block, _) => {
          self.record(
            names,
            stmt,
            *r,
            (!names.node.readable_syntax()).then(|| Hint::Name("index".into())),
            None,
          );
          let depth = self.traversals.len();
          if names.readable {
            self
              .traversals
              .extend(self.traversal(names.node, *r, bounds, block));
          }
          self.collect(names, block);
          self.traversals.truncate(depth);
        }
        Stmt::Each(r, count, _, block, _) => {
          for i in *r..r + count {
            self.record(names, stmt, i, None, None);
          }
          self.collect(names, block);
        }
        Stmt::If(_, a, b) | Stmt::While(a, _, b, _) => {
          self.collect(names, a);
          self.collect(names, b);
        }
        Stmt::ElseIf(arms, tail) => {
          for (_, arm) in arms {
            self.collect(names, arm);
          }
          self.collect(names, tail);
        }
        Stmt::Repeat(block, ..) => self.collect(names, block),
        _ => {}
      }
    }
  }
}

// A fallback or arithmetic update can keep the original name.
// A replacement, a comparison or a call can change the role entirely.
fn updates_binding(value: &Expr, slot: usize) -> bool {
  let Binary(op, left, _, _) = value else {
    return false;
  };
  matches!(**left, Reg(r) | RetainedLocal(r) if r == slot)
    && (matches!(*op, "or" | "..") || crate::bytecode::Arithmetic::opcode(op).is_some())
}

// In receiver and receiver.field the field is the only named
// source of the result. An unrelated condition gives weaker evidence.
fn optional_field<'a>(node: &'a Node, value: &Expr) -> Option<&'a str> {
  let Binary("and", guard, access, _) = value else {
    return None;
  };
  let Field(owner, field) = access.as_ref() else {
    return None;
  };
  let mut tested = guard.as_ref();
  while let Binary("and", _, last, _) = tested {
    tested = last;
  }
  if let Binary("~=", a, b, _) = tested {
    let nil = |v: &Expr| {
      matches!(v, Nil)
        || matches!(v, K(i) if matches!(node.f.constants.get(*i), Some(Constant::Nil)))
    };
    tested = if nil(a) {
      b
    } else if nil(b) {
      a
    } else {
      return None;
    };
  }
  // Matching access paths provide naming evidence only. Repeating
  // the lookup can still invoke a metamethod and return another value.
  if tested.common_binding(owner).is_none()
    && !(matches!(tested, Field(..) | Global(_)) && tested == owner.as_ref())
  {
    return None;
  }
  key(node, field)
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

pub(in crate::render) fn infer(
  node: &Node,
  body: &[Stmt],
  reserved: &HashSet<String>,
  receiver: bool,
  parent: Option<(&Aliases, &[Capture])>,
) -> Inferred {
  let mut assignments = Assignments::default();
  let readable = node.readable_syntax() && node.f.locals.is_empty();
  let aliases = if readable {
    Aliases::collect(node, body, parent)
  } else {
    Aliases::default()
  };
  let names = Hints {
    node,
    readable,
    receiver,
    aliases: &aliases,
    exports: if readable && node.f.id == 0 {
      exported_table(node, body)
    } else {
      None
    },
  };
  assignments.collect(&names, body);
  let receivers = assignments.receivers(node);
  let mut bindings = assignments.bindings;
  let mut uses = assignments.uses;
  // A generic role seen only in this scope can displace a more
  // useful name in a nested function. Count it when checking for
  // conflicting uses, then keep only specific roles for captures.
  uses.parameters.retain(|r, role| {
    !node.captured.contains(*r) || !matches!(*role, Some("tbl" | "key" | "value" | "items"))
  });
  for (binding, writes) in &mut bindings {
    if uses.called.contains(binding) {
      if writes.single_value && writes.hint.is_none() {
        writes.hint = aliases
          .callee_name(binding.slot)
          .map(|name| Hint::Name(lower_initial_word(name)));
      }
    } else if writes.builds_text && !writes.single_value {
      writes.hint = Some(Hint::Result("text"));
    } else if writes.requires_call {
      writes.hint = aliases.library_name(binding.slot).map(Hint::Result);
    }
    // A field can identify an otherwise unnamed local only when it
    // holds one value and all of its named stores agree.
    if writes.single_value && writes.hint.as_ref().and_then(Hint::explicit).is_none() {
      if let Some(Some(field)) = uses.fields.get(binding) {
        let field = if field == "__index" && assignments.owners.is_prototype(binding) {
          "prototype"
        } else {
          field
        };
        writes.hint = Some(Hint::Name(field.to_owned()));
      }
    }
  }
  // Keep the distinguishing parent of two imports such as net.client
  // and db.client. The usual lexical allocator handles remaining clashes.
  let mut seen = HashSet::new();
  let mut repeated = HashSet::new();
  for name in bindings
    .values()
    .filter_map(|writes| writes.hint.as_ref()?.explicit())
  {
    if !seen.insert(name) {
      repeated.insert(name);
    }
  }
  let mut names = Inferred {
    receivers,
    ..Inferred::default()
  };
  if receiver
    && readable
    && node.stable_parameters.contains(0)
    && !reserved.contains("self")
    && !uses.parameters.contains_key(&0)
  {
    names.defaults.insert(0, "self".into());
  }
  for (&r, &role) in &uses.parameters {
    if let Some(name) = role {
      names.defaults.insert(r, name.to_owned());
    }
  }
  // These hints must not displace a stronger name, even when its
  // parameter or the local that claims it occurs later in the source.
  let callback = uses.callback().map(|r| (r, "callback"));
  for (r, name) in callback.into_iter().chain(uses.field_roles()) {
    if !reserved.contains(name)
      && !seen.contains(name)
      && !node.parameter_names.contains(&Some(name))
      && !names.defaults.values().any(|other| other == name)
    {
      names.defaults.entry(r).or_insert_with(|| name.to_owned());
    }
  }
  for (binding @ &Binding { owner, slot: r }, writes) in &bindings {
    // The function header names incoming values. A later assignment to
    // the same register cannot describe the original parameter.
    if r < usize::from(node.f.signature.parameters) {
      continue;
    }
    // Decide call roles after the stronger field and import hints.
    // A weak role should never qualify an import or displace a field.
    let owner = owner.or_else(|| assignments.scoped.contains(r).then_some(writes.first));
    let mut name = if let Some(name) = writes.hint.as_ref().and_then(Hint::explicit) {
      name.to_owned()
    } else {
      let input = uses.local_role(binding).filter(|_| writes.single_value);
      let result = match writes.hint {
        Some(Hint::Result(role)) => Some(role),
        _ => None,
      };
      // An operation like string.upper describes its result more
      // precisely than the next string function's "text" input.
      let role = match input {
        Some("text" | "items") => result.or(input),
        _ => input.or(result),
      };
      let wrapper = match writes.hint {
        Some(Hint::Function(i)) if writes.single_value => {
          node.children.get(i).and_then(functions::name)
        }
        _ => None,
      };
      let Some(name) = wrapper.or_else(|| role.map(str::to_owned)) else {
        continue;
      };
      if seen.contains(name.as_str()) {
        names.priority.roles.insert(Binding { owner, slot: r });
      }
      name
    };
    if let Some(Hint::Import(path)) = &writes.hint {
      let base = name.as_str();
      if repeated.contains(base) || reserved.contains(base) {
        if let Some(parent) = path.rsplit(['.', '/']).nth(1).filter(|s| !s.is_empty()) {
          let qualified = format!("{parent}_{base}");
          if node.f.language.can_bind(&qualified) {
            name = qualified;
          }
        }
      }
    }
    // An unrelated inner binding must not inherit a frame-level hint.
    // Defer the outer name too when a scope reuses its register.
    if let Some(start) = owner {
      if node.f.language.can_bind(&name)
        && !node.cells.contains(r)
        && !node.environments.contains(&crate::ir::Capture::Local(r))
      {
        names.locals.insert((start, r), name);
      }
    } else {
      names.defaults.insert(r, name);
    }
  }
  if !names.priority.roles.is_empty() {
    names.priority.claimed = seen.into_iter().map(str::to_owned).collect();
  }
  names.aliases = aliases.for_children(node);
  names
}

struct Hints<'a, 'f> {
  node: &'a Node<'f>,
  readable: bool,
  receiver: bool,
  exports: Option<usize>,
  aliases: &'a Aliases,
}

impl Hints<'_, '_> {
  fn result(&self, r: usize, values: &[Expr], position: usize) -> Option<Hint> {
    // Only the last RHS can supply additional results. Parentheses
    // or a non-call operand never imply a name for a later slot.
    let index = position.min(values.len().checked_sub(1)?);
    let result = position - index;
    let mut source = &values[index];
    if self.readable {
      source = match source {
        Spread(value) => value,
        SingleResult(value) | RetainedInitializer(value) if result == 0 => value,
        value => value,
      };
      if let Call(f, args, _) = source {
        // On success assert forwards its arguments, including multiple
        // results only when the final argument has an open result list.
        if self.aliases.symbol(self.node, f) == Some(("", "assert"))
          && (result < args.len() || matches!(args.last(), Some(Spread(_))))
        {
          return self.result(r, args, result);
        }
        if let Some(name) = self.call(f, args, result) {
          return Some(name);
        }
      }
      if let Method(receiver, name, args, _) = source {
        if let Some(&role) = library::method(self, receiver, name, args)
          .results
          .get(result)
        {
          return Some(Hint::Result(role));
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
      Global(k) => global_name(node.f, *k).map(lower_initial_word),
      Closure { prototype, .. } if self.readable && !node.written_captures.contains(r) => {
        return Some(Hint::Function(*prototype));
      }
      Table { .. } if self.exports == Some(r) => Some("exports".into()),
      Unary(UnaryOp::Length, _) if self.readable => Some("length".into()),
      Binary("and", ..) if self.readable => optional_field(node, source).map(str::to_owned),
      Binary("or", first, fallback, _) if self.readable => {
        let name = match first.as_ref() {
          Field(_, k) => key(node, k)?,
          value => optional_field(node, value)?,
        };
        match fallback.as_ref() {
          K(_) | Bool(_) | Nil | Table { .. } | Reg(_) | RetainedLocal(_) | Up(_) => {
            Some(name.into())
          }
          Field(_, other) if key(node, other) == Some(name) => Some(name.into()),
          _ => None,
        }
      }
      _ => None,
    }
    .map(Hint::Name)
  }

  fn call(&self, f: &Expr, args: &[Expr], result: usize) -> Option<Hint> {
    // A module path is more informative than the generic pcall result.
    let symbol = |f| self.aliases.symbol(self.node, f);
    match (symbol(f)?, result, args) {
      (("", "require"), 0, [path]) => return module(self.node, path),
      (("", "pcall"), 1, [load, path]) if symbol(load) == Some(("", "require")) => {
        return module(self.node, path);
      }
      _ => {}
    }
    library::signature(self, f, args)
      .results
      .get(result)
      .copied()
      .map(Hint::Result)
  }
}

fn module(node: &Node, expr: &Expr) -> Option<Hint> {
  let index = match expr {
    K(index) => *index,
    Reg(_) | RetainedLocal(_) | Global(_) | Up(_) | Field(..) | Binary("..", ..) => {
      return Some(Hint::Result("module"))
    }
    _ => return None,
  };
  let path = constant_text(node.f.constants.get(index)?.as_string()?)?;
  if !path
    .bytes()
    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'/' | b'-'))
  {
    return None;
  }
  let hint = Hint::Import(path.replace('-', "_"));
  let name = hint.explicit()?;
  (name != "_" && node.f.language.can_bind(name)).then_some(hint)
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
