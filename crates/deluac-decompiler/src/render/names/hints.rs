//! Use a name only when all surviving assignments to a binding agree.

mod aliases;
mod functions;
mod library;
mod parameters;
mod receivers;
mod tables;
mod updates;
mod usage;

pub(in crate::render) use aliases::Aliases;

use crate::dialect::constant_text;
use crate::func::Constant;
use crate::ir::{global_name, Capture, Expr, Node, Stmt, UnaryOp};
use crate::registers::{range, Registers};
use crate::render::key;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use updates::Updates;
use usage::{Traversal, Uses};
use Expr::*;

#[derive(PartialEq)]
enum Hint {
  Name(String),
  Import(String),
  Function(usize),
  Result(&'static str),
  Component(String),
}

impl Hint {
  fn explicit(&self) -> Option<&str> {
    match self {
      Self::Name(name) => Some(name),
      Self::Import(path) => path.rsplit(['.', '/']).next(),
      Self::Function(_) | Self::Result(_) | Self::Component(_) => None,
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
  updates: Option<Updates>,
}

// A target selects one result of one RHS expression. Only the final
// expression can expand. Padding after a scalar has no naming evidence.
#[derive(Clone, Copy)]
struct AssignedValue<'a> {
  source: &'a Expr,
  result: usize,
  count: usize,
}

impl<'a> AssignedValue<'a> {
  fn select(values: &'a [Expr], position: usize, targets: usize) -> Option<Self> {
    let last = values.len().checked_sub(1)?;
    let index = position.min(last);
    let source = &values[index];
    let result = position - index;
    let count = if index == last && matches!(source, Call(..) | Method(..) | Spread(_)) {
      targets - index
    } else {
      1
    };
    (result < count).then_some(Self {
      source,
      result,
      count,
    })
  }
}

impl Assignment {
  fn is_index(&self) -> bool {
    !self.single_value && matches!(self.updates, Some(Updates::Index))
  }
}

#[derive(Default)]
struct Assignments<'a> {
  scopes: Vec<(Registers, *const Stmt)>,
  scoped: Registers,
  bindings: HashMap<Binding, Assignment>,
  uses: Uses<'a>,
  owners: receivers::Owners<'a>,
  tables: HashMap<Binding, tables::Contents<'a>>,
  traversals: Vec<Traversal>,
  has_iterators: bool,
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
    // A closure can change a table's contents without assigning its slot.
    if names.readable
      && matches!(source, Some(Table {fields, ..}) if fields.is_empty())
      && !(names.node.captured | names.node.cells).contains(r)
    {
      self.tables.insert(binding, tables::Contents::Empty);
    }
    self
      .bindings
      .entry(binding)
      .and_modify(|writes| {
        writes.requires_call |= requires_call;
        writes.single_value = false;
        writes.updates = writes
          .updates
          .and_then(|prior| prior.update(names.node, r, source?));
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
        updates: source.and_then(|value| Updates::initial(names, r, value)),
      });
  }

  fn collect(&mut self, names: &Hints<'a, '_>, body: &[Stmt]) {
    for stmt in body {
      self.inspect_reads(names, stmt);
      match stmt {
        Stmt::Set(to, values) => {
          for (i, lhs) in to.iter().enumerate() {
            if let Reg(r) | RetainedLocal(r) = lhs {
              let input = AssignedValue::select(values, i, to.len())
                .filter(|v| names.readable || v.result == 0);
              let source = input.map(|v| v.source);
              let hint = input
                .and_then(|v| names.result(*r, v))
                .or_else(|| match source {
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
        Stmt::For(r, bounds, block, _) | Stmt::Each(r, _, bounds, block, _) => {
          let (count, generic) = match stmt {
            Stmt::Each(_, count, ..) => (*count, true),
            _ => (1, false),
          };
          self.has_iterators |= generic;
          // The bounds use the enclosing scope. Loop variables belong
          // only to the body, even when later locals reuse their slots.
          let slots = range(*r, *r + count);
          if names.readable {
            self.scoped |= slots;
            self.scopes.push((slots, std::ptr::from_ref(stmt)));
          }
          for i in slots.iter() {
            let hint =
              (!generic && !names.node.readable_syntax()).then(|| Hint::Name("index".into()));
            self.record(names, stmt, i, hint, None);
          }
          let depth = self.traversals.len();
          if names.readable {
            let traversal = if generic {
              self.iteration(names, *r, bounds, block)
            } else {
              self.traversal(names.node, *r, bounds, block)
            };
            self.traversals.extend(traversal);
          }
          self.collect(names, block);
          self.traversals.truncate(depth);
          if names.readable {
            self.scopes.pop();
          }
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
  assignments.sequence_inputs();
  let receivers = assignments.receivers(node);
  let mut bindings = assignments.bindings;
  let mut uses = assignments.uses;
  for (binding, writes) in &mut bindings {
    if uses.called.contains(binding) {
      if writes.single_value && writes.hint.is_none() {
        writes.hint = aliases
          .callee_name(&Reg(binding.slot))
          .map(|name| Hint::Name(lower_initial_word(name)));
      }
    } else if let Some(role) = writes
      .updates
      .filter(|_| !writes.single_value)
      .and_then(Updates::name)
    {
      writes.hint = Some(Hint::Result(role));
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
    defaults: names.incoming_names(&mut uses, &assignments.owners, reserved, &seen),
    receivers,
    ..Inferred::default()
  };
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
      let result = match &writes.hint {
        Some(Hint::Result(role)) => Some(*role),
        Some(Hint::Component(name)) => Some(name.as_str()),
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
      let Some(name) = wrapper.or_else(|| role.map(str::to_owned)).or_else(|| {
        assignments
          .tables
          .get(binding)
          .filter(|_| writes.single_value)?
          .name(&bindings)
      }) else {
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
  let has_iterators = assignments.has_iterators;
  let globals = aliases.declaration_aliases(node, &uses.single_globals, &names);
  names.aliases = aliases.for_scope(node, has_iterators, globals);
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
  fn result(&self, r: usize, input: AssignedValue<'_>) -> Option<Hint> {
    let AssignedValue {
      mut source,
      result,
      count,
    } = input;
    if self.readable {
      source = match source {
        Spread(value) => value,
        SingleResult(value) | RetainedInitializer(value) if result == 0 => value,
        value => value,
      };
      if let Call(f, args, _) = source {
        // On success assert forwards its arguments, including multiple
        // results only when the final argument has an open result list.
        if self.aliases.symbol(self.node, f) == Some(("", "assert")) {
          let forwarded = if matches!(args.last(), Some(Spread(_))) {
            count
          } else {
            count.min(args.len())
          };
          if result >= forwarded {
            return None;
          }
          return self.result(r, AssignedValue::select(args, result, forwarded)?);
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
    let node = self.node;
    let getter = |name: &str| {
      if self.readable {
        if let Some(hint) = accessor(name, result, count) {
          return Some(hint);
        }
      }
      if result != 0 {
        return None;
      }
      call_result_name(name).map(Hint::Name)
    };
    match source {
      Call(f, _, _) => {
        return match f.as_ref() {
          Global(k) => getter(global_name(node.f, *k)?),
          Field(_, k) => getter(key(node, k)?),
          _ if self.readable => getter(self.aliases.callee_name(f)?),
          _ => None,
        }
      }
      Method(_, name, _, _) => return getter(name),
      _ if result != 0 => return None,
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
  aliases: Option<&Aliases>,
  iter: &[Expr],
  count: usize,
) -> &'static [&'static str] {
  let direct = Aliases::default();
  let names = aliases.unwrap_or(&direct);
  let readable = n.readable_syntax();
  if let Some(keys) = tables::iteration_keys(n, names, iter) {
    return match keys {
      tables::Keys::Sequence => &["index", "item"],
      tables::Keys::Map => &["key", "value"],
    };
  }
  match iter {
    [Spread(call)] => match call.as_ref() {
      Call(f, args, _) => match names.symbol(n, f) {
        Some(("utf8", "codes")) if readable => &["offset", "codepoint"],
        Some(("io", "lines")) if readable && count == 1 && args.len() <= 1 => &["line"],
        Some(("string", "gmatch")) if readable && count == 1 => &["match"],
        _ => &[],
      },
      Method(_, name, args, _) if readable && count == 1 && name == "lines" && args.is_empty() => {
        &["line"]
      }
      Method(receiver, name, _, _)
        if readable && count == 1 && name == "gmatch" && names.is_text(n, receiver) =>
      {
        &["match"]
      }
      _ => &[],
    },
    _ => &[],
  }
}

fn prefixed(prefix: &str, field: &str) -> Option<String> {
  let first = field.as_bytes().first()?;
  first.is_ascii_alphabetic().then(|| {
    format!(
      "{prefix}{}{}",
      first.to_ascii_uppercase() as char,
      &field[1..]
    )
  })
}

// A flat API can prefix an accessor with several scope names.
// Only accept a verb at a word boundary, skipping names like target_id.
fn accessor(mut name: &str, result: usize, count: usize) -> Option<Hint> {
  let getter = |stem: String| {
    if count > 1 {
      Hint::Component(component(stem, result, count))
    } else {
      Hint::Name(stem)
    }
  };
  loop {
    if let Some(suffix) = name.strip_prefix("get_") {
      return (!suffix.is_empty() && !suffix.starts_with('_')).then(|| getter(suffix.to_owned()));
    }
    if let Some(suffix) = name
      .strip_prefix("get")
      .or_else(|| name.strip_prefix("Get"))
    {
      if suffix
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_uppercase)
      {
        return Some(getter(lower_initial_word(suffix)));
      }
    }
    if ["is", "has", "can"].iter().any(|verb| {
      name
        .strip_prefix(verb)
        .and_then(|s| s.as_bytes().first())
        .is_some_and(|c| *c == b'_' || c.is_ascii_uppercase())
    }) {
      return (result == 0).then(|| Hint::Name(name.to_owned()));
    }
    let (scope, tail) = name.split_once('_')?;
    if scope.is_empty() || !scope.bytes().all(|c| c.is_ascii_alphanumeric()) {
      return None;
    }
    name = tail;
  }
}

// Use component names only for a complete word and a matching arity.
// An arbitrary getter says nothing about the meaning of its extra results.
fn component(stem: String, index: usize, count: usize) -> String {
  if matches!(count, 2 | 3) {
    for word in ["pos", "position", "offset", "point", "size"] {
      let Some(split) = stem.len().checked_sub(word.len()) else {
        continue;
      };
      let Some(suffix) = stem.get(split..) else {
        continue;
      };
      let snake = stem[..split].ends_with('_');
      if !suffix.eq_ignore_ascii_case(word)
        || split > 0 && !snake && !suffix.as_bytes()[0].is_ascii_uppercase()
      {
        continue;
      }
      if word == "size" {
        let dimension = ["Width", "Height", "Depth"][index];
        if split == 0 || snake {
          return format!("{}{}", &stem[..split], dimension.to_ascii_lowercase());
        }
        return format!("{}{dimension}", &stem[..split]);
      }
      let axis = ["X", "Y", "Z"][index];
      return if snake {
        format!("{stem}_{}", axis.to_ascii_lowercase())
      } else {
        format!("{stem}{axis}")
      };
    }
  }
  if index == 0 {
    stem
  } else {
    format!("{stem}_{}", index + 1)
  }
}

fn call_result_name(name: &str) -> Option<String> {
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
