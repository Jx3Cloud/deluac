//! Resolve a header against the lifted program before allocating any names.
//! Only declared names and types enter this analysis. In particular a guessed
//! local name can never turn a receiver into a known type.
mod graph;

use super::{Binding, Hint, Node};
use crate::source::{Header, Role, Signature};
use graph::{CallSite, Definition, Graph, List, Value};
use std::collections::{HashMap, HashSet};

// A fixed register list cannot take more results than fit in a Lua frame.
const MAX_RESULTS: usize = u8::MAX as usize;
// Malformed or self-referential definitions must not form unbounded paths.
const MAX_LINKS: usize = 256;

#[derive(Default)]
pub(in crate::render) struct SignatureNames {
  names: HashMap<(usize, Binding), (String, Rank)>,
  pub(super) methods: HashSet<usize>,
}

impl SignatureNames {
  pub(super) fn name(&self, node: &Node, binding: Binding, hint: Option<&Hint>) -> Option<&str> {
    let (name, rank) = self.names.get(&(node.f.id, binding))?;
    // A parameter at a call site describes one use of a value. Preserve a
    // field or import that already distinguishes it from other arguments.
    if *rank < Rank::Result && hint.and_then(Hint::explicit).is_some() {
      return None;
    }
    Some(name)
  }

  pub(in crate::render) fn collect(root: &Node, header: &Header) -> Self {
    let mut graph = Graph::default();
    graph.visit(root, Vec::new());
    let analysis = Analysis::new(&graph, header);
    // A recursive wrapper can keep adding results. In that case preserve
    // direct declarations without relying on any inferred signatures.
    let Some(facts) = analysis.resolve(true).or_else(|| analysis.resolve(false)) else {
      return Self::default();
    };
    Self {
      methods: analysis
        .implementations
        .iter()
        .filter(|imp| imp.receiver.is_some())
        .map(|imp| imp.id)
        .collect(),
      names: graph
        .slots
        .iter()
        .filter_map(|(&key, &id)| {
          let name = facts.locals[id].name;
          Some((key, (name.value?.to_owned(), name.rank)))
        })
        .collect(),
    }
  }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
  #[default]
  Unknown,
  Caller,
  Inferred,
  Argument,
  Result,
  Parameter,
}

// A disagreement at the same rank stays ambiguous, even after a third use.
// Type and name evidence are independent. Two APIs can agree on only one.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Choice<'a> {
  rank: Rank,
  value: Option<&'a str>,
}

impl<'a> Choice<'a> {
  fn suggest(&mut self, value: Option<&'a str>, rank: Rank) {
    // An unknown argument at one call site prevents consensus among callers.
    // Omitting a type or name from a declaration gives no evidence either way.
    if value.is_none() && rank != Rank::Caller {
      return;
    }
    if self.rank < rank {
      *self = Self { rank, value };
    } else if self.rank == rank && self.value != value {
      self.value = None;
    }
  }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Fact<'a> {
  name: Choice<'a>,
  ty: Choice<'a>,
}

impl<'a> Fact<'a> {
  fn declared(role: &'a Role, rank: Rank) -> Self {
    let mut fact = Self::default();
    fact.name.suggest(role.name.as_deref(), rank);
    fact.ty.suggest(role.ty.as_deref(), rank);
    fact
  }

  fn suggest(&mut self, other: Self, rank: Rank) {
    // A caller cannot supply its own evidence through the formal parameter.
    if rank != Rank::Inferred || other.name.rank != Rank::Caller {
      self.name.suggest(other.name.value, rank);
    }
    if rank != Rank::Inferred || other.ty.rank != Rank::Caller {
      self.ty.suggest(other.ty.value, rank);
    }
  }
}

#[derive(PartialEq, Eq)]
struct Facts<'a> {
  locals: Vec<Fact<'a>>,
  results: Vec<Vec<Fact<'a>>>,
}

impl<'a> Facts<'a> {
  fn empty(graph: &Graph) -> Self {
    Self {
      locals: vec![Fact::default(); graph.definitions.len()],
      results: vec![Vec::new(); graph.calls.len()],
    }
  }

  fn result(&self, call: usize, index: usize) -> Fact<'a> {
    self.results[call].get(index).copied().unwrap_or_default()
  }

  fn width(&self, list: &List) -> usize {
    let count = list.values.len();
    if let Some(Value::Result(id, _)) = list.values.last().filter(|_| list.open) {
      return count - 1 + self.results[*id].len();
    }
    count
  }
}

// Aliases of the same returned object share member writes. Distinct returns,
// even from the same call, must not invalidate one another.
#[derive(PartialEq, Eq, Hash)]
enum Root {
  Global,
  Local(usize),
  Result(usize, usize),
}

#[derive(PartialEq, Eq, Hash)]
struct Path {
  root: Root,
  name: String,
}

impl Path {
  fn field(mut self, key: &str) -> Self {
    if !self.name.is_empty() {
      self.name.push('.');
    }
    self.name.push_str(key);
    self
  }

  fn global(&self) -> Option<&str> {
    (self.root == Root::Global).then_some(&self.name)
  }

  fn replaced(&self, writes: &HashSet<String>) -> bool {
    let Some(mut path) = self.global() else {
      return false;
    };
    loop {
      if writes.contains(path) {
        return true;
      }
      let Some((parent, _)) = path.rsplit_once('.') else {
        return false;
      };
      path = parent;
    }
  }
}

impl<'a> Graph<'a> {
  fn origin(&self, mut value: Value<'a>) -> Value<'a> {
    for _ in 0..MAX_LINKS {
      let Value::Local(id) = value else {
        return value;
      };
      match self.definitions[id] {
        Definition::Single(Value::Unknown | Value::Table) | Definition::Input => return value,
        Definition::Single(source) => value = source,
        _ => return Value::Unknown,
      }
    }
    Value::Unknown
  }

  fn path(&self, mut value: Value<'a>) -> Option<Path> {
    let mut fields = Vec::new();
    let mut base = loop {
      match self.origin(value) {
        Value::Global(name) => {
          break Path {
            root: Root::Global,
            name: name.into(),
          }
        }
        Value::Local(id) => {
          break Path {
            root: Root::Local(id),
            name: String::new(),
          }
        }
        Value::Result(call, index) => {
          break Path {
            root: Root::Result(call, index),
            name: String::new(),
          }
        }
        Value::Member(i) if fields.len() < self.fields.len().min(MAX_LINKS) => {
          let (owner, field) = self.fields[i];
          fields.push(field);
          value = owner;
        }
        _ => return None,
      }
    };
    for name in fields.into_iter().rev() {
      base = base.field(name);
    }
    Some(base)
  }
}

struct Implementation<'a> {
  id: usize,
  receiver: Option<&'a str>,
  signature: &'a Signature,
}

struct Analysis<'a, 'g> {
  graph: &'g Graph<'a>,
  header: &'a Header,
  stores: HashMap<Path, Option<usize>>,
  replaced: HashSet<String>,
  implementations: Vec<Implementation<'a>>,
}

impl<'a, 'g> Analysis<'a, 'g> {
  fn new(graph: &'g Graph<'a>, header: &'a Header) -> Self {
    let mut stores = HashMap::new();
    let mut replaced = HashSet::new();
    for &(target, value) in &graph.stores {
      let Some(path) = graph.path(target) else {
        continue;
      };
      let origin = graph.origin(value);
      // A module may initialize a table and then define methods on it.
      // Replacing it or one of its owners invalidates the entire lookup.
      if stores.contains_key(&path) || !matches!(origin, Value::Function(_) | Value::Table) {
        if let Some(name) = path.global() {
          replaced.insert(name.to_owned());
        }
      }
      let function = match origin {
        Value::Function(id) => Some(id),
        _ => None,
      };
      stores
        .entry(path)
        .and_modify(|id| *id = None)
        .or_insert(function);
    }
    let implementations = stores
      .iter()
      .filter(|(path, _)| !path.replaced(&replaced))
      .filter_map(|(path, &id)| {
        let id = id?;
        let name = path.global()?;
        if let Some(signature) = header.functions.get(name) {
          return Some(Implementation {
            id,
            receiver: None,
            signature,
          });
        }
        let (owner, method) = name.rsplit_once('.')?;
        let ty = header.globals.get(owner).map_or(owner, String::as_str);
        let (ty, signature) = header.method(ty, method)?;
        Some(Implementation {
          id,
          receiver: Some(ty),
          signature,
        })
      })
      .collect();
    Self {
      graph,
      header,
      stores,
      replaced,
      implementations,
    }
  }

  // Losing a stable path makes the receiver unknown. An explicit wildcard
  // can still apply to a colon call, just as it can for an unnamed local.
  fn stable_path(&self, value: Value<'a>) -> Option<Path> {
    self
      .graph
      .path(value)
      .filter(|p| !p.replaced(&self.replaced))
  }

  fn fact(&self, prior: &Facts<'a>, value: Value<'a>) -> Fact<'a> {
    match value {
      Value::Local(id) => prior.locals[id],
      Value::Result(id, index) => prior.result(id, index),
      Value::Global(_) | Value::Member(_) => {
        let mut fact = Fact::default();
        if let Some(path) = self.stable_path(value) {
          if let Some(ty) = path.global().and_then(|s| self.header.globals.get(s)) {
            fact.ty.suggest(Some(ty), Rank::Result);
          }
        }
        fact
      }
      _ => Fact::default(),
    }
  }

  // A dot declaration takes ordinary arguments even when selected by type.
  // Calling a colon declaration through a field requires an explicit self.
  fn declared(
    &self,
    prior: &Facts<'a>,
    call: &CallSite<'a>,
    path: Option<&Path>,
  ) -> Option<(&'a Signature, usize)> {
    if let Some(method) = call.method {
      let typed = self.fact(prior, call.target).ty.value;
      let signature = if let Some(ty) = typed {
        self.header.method(ty, method)
      } else {
        path
          .and_then(Path::global)
          .and_then(|p| self.header.method(p.rsplit_once('.')?.0, method))
          .or_else(|| self.header.method("_", method))
      };
      return signature.map(|(_, signature)| (signature, 0));
    }
    if let Some(signature) = path
      .and_then(Path::global)
      .and_then(|name| self.header.functions.get(name))
    {
      return Some((signature, 0));
    }
    let Value::Member(i) = self.graph.origin(call.target) else {
      return None;
    };
    let (owner, method) = self.graph.fields[i];
    let owner_type = self.fact(prior, owner).ty.value;
    if let Some(ty) = owner_type.filter(|_| path.is_some_and(|p| !self.stores.contains_key(p))) {
      if let Some(signature) = self.header.functions.get(&format!("{ty}.{method}")) {
        return Some((signature, 0));
      }
    }
    let first = *call.args.values.first()?;
    let ty = self.fact(prior, first).ty.value?;
    let matches_owner =
      owner_type == Some(ty) || self.stable_path(owner).as_ref().and_then(Path::global) == Some(ty);
    if !matches_owner {
      return None;
    }
    self
      .header
      .method(ty, method)
      .map(|(_, signature)| (signature, 1))
  }

  fn implementations(&self, next: &mut Facts<'a>) {
    for &Implementation {
      id,
      receiver,
      signature,
    } in &self.implementations
    {
      let Some(function) = self.graph.functions.get(&id) else {
        continue;
      };
      let mut params = function.params.iter();
      if let Some(ty) = receiver {
        let Some(&slot) = params.next() else { continue };
        if matches!(self.graph.definitions[slot], Definition::Input) {
          next.locals[slot].ty.suggest(Some(ty), Rank::Parameter);
          next.locals[slot]
            .name
            .suggest(Some("self"), Rank::Parameter);
        }
      }
      for (&slot, role) in params.zip(&signature.inputs) {
        self.argument(
          next,
          Value::Local(slot),
          Fact::declared(role, Rank::Parameter),
          Rank::Parameter,
        );
      }
      for exit in &function.exits {
        for (i, role) in signature.results.iter().enumerate() {
          self.argument(
            next,
            exit.at(i),
            Fact::declared(role, Rank::Argument),
            Rank::Argument,
          );
        }
      }
    }
  }

  fn argument(&self, next: &mut Facts<'a>, mut value: Value<'a>, role: Fact<'a>, rank: Rank) {
    // Backward flow stops at the value's origin. Arithmetic, calls and
    // arbitrary table accesses are never aliases for one of their operands.
    for _ in 0..MAX_LINKS {
      let Value::Local(id) = value else { break };
      let definition = self.graph.definitions[id];
      if matches!(definition, Definition::Unstable | Definition::Unset) {
        break;
      }
      next.locals[id].suggest(role, rank);
      let Definition::Single(source) = definition else {
        break;
      };
      value = source;
    }
  }

  fn outputs(&self, prior: &Facts<'a>, exits: &[List<'a>]) -> Vec<Fact<'a>> {
    let width = exits
      .iter()
      .map(|list| prior.width(list))
      .min()
      .unwrap_or(0)
      .min(MAX_RESULTS);
    (0..width)
      .map(|i| {
        let mut values = exits.iter().map(|list| self.fact(prior, list.at(i)));
        let mut common = values.next().unwrap_or_default();
        for other in values {
          if common.name.value != other.name.value {
            common.name = Choice::default();
          }
          if common.ty.value != other.ty.value {
            common.ty = Choice::default();
          }
        }
        if common.name.value.is_some() {
          common.name.rank = Rank::Inferred;
        }
        if common.ty.value.is_some() {
          common.ty.rank = Rank::Inferred;
        }
        common
      })
      .collect()
  }

  // Rebuild each round. A newly known type can replace a wildcard and
  // disagreement between callers can retract an earlier hint.
  fn resolve(&self, infer_calls: bool) -> Option<Facts<'a>> {
    let mut facts = Facts::empty(self.graph);
    for _ in 0..32 {
      let mut next = self.step(&facts, infer_calls);
      for outputs in &mut next.results {
        while outputs
          .last()
          .is_some_and(|f| f.name.value.is_none() && f.ty.value.is_none())
        {
          outputs.pop();
        }
      }
      if next == facts {
        return Some(facts);
      }
      facts = next;
    }
    None
  }

  fn step(&self, prior: &Facts<'a>, infer_calls: bool) -> Facts<'a> {
    let mut next = Facts::empty(self.graph);
    for (id, def) in self.graph.definitions.iter().enumerate() {
      if let Definition::Single(source) = def {
        next.locals[id] = self.fact(prior, *source);
      }
    }
    self.implementations(&mut next);
    let mut summaries = HashMap::new();
    for (index, call) in self.graph.calls.iter().enumerate() {
      let path = self.stable_path(call.target).map(|p| match call.method {
        Some(key) => p.field(key),
        None => p,
      });
      let stored = path.as_ref().and_then(|path| self.stores.get(path));
      if stored == Some(&None) {
        continue;
      }
      let callee = match self.graph.origin(call.target) {
        Value::Function(id) if call.method.is_none() => Some(id),
        _ => stored.copied().flatten(),
      };
      if let Some(id) = callee.filter(|_| infer_calls) {
        if let Some(function) = self.graph.functions.get(&id) {
          let offset = usize::from(call.method.is_some());
          for (i, &slot) in function.params.iter().enumerate() {
            let actual = if i < offset {
              call.target
            } else {
              call.args.at(i - offset)
            };
            let mut supplied = self.fact(prior, actual);
            if i < offset {
              // A method's implicit self is local to that method.
              supplied.name = Choice::default();
            } else {
              self.argument(&mut next, actual, prior.locals[slot], Rank::Inferred);
            }
            if matches!(self.graph.definitions[slot], Definition::Input) {
              next.locals[slot].suggest(supplied, Rank::Caller);
            }
          }
          let summary = summaries
            .entry(id)
            .or_insert_with(|| self.outputs(prior, &function.exits));
          next.results[index].clone_from(summary);
        }
      } else if call.method.is_none()
        && path.as_ref().and_then(Path::global) == Some("assert")
        && stored.is_none()
      {
        next.results[index] = (0..prior.width(&call.args).min(MAX_RESULTS))
          .map(|i| self.fact(prior, call.args.at(i)))
          .collect();
      }

      // A stub may describe only the input types, or name only some results.
      // Its claims take precedence without erasing the rest of the summary.
      if let Some((signature, offset)) = self.declared(prior, call, path.as_ref()) {
        for (i, role) in signature.inputs.iter().enumerate() {
          self.argument(
            &mut next,
            call.args.at(i + offset),
            Fact::declared(role, Rank::Argument),
            Rank::Argument,
          );
        }
        let results = &mut next.results[index];
        results.resize(
          results.len().max(signature.results.len().min(MAX_RESULTS)),
          Fact::default(),
        );
        for (result, role) in results.iter_mut().zip(&signature.results) {
          result.name.suggest(role.name.as_deref(), Rank::Result);
          result.ty.suggest(role.ty.as_deref(), Rank::Result);
        }
      }
    }
    next
  }
}
