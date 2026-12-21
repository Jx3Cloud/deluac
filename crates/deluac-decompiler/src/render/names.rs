//! Choose local names from lexical lifetimes and reads.

mod hints;
pub(super) use hints::{infer, iterator_roles, Aliases, SignatureNames};

use super::{allocate, choose_name, NamingMode, Scope};
use crate::bytecode::{fields, Op, Word};
use crate::ir::{Capture, Expr, Node, Stmt};
use crate::pass::Analyze;
use crate::registers::{slot, Registers};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

struct Local<'a> {
  name: &'a str,
  start: u64,
  end: u64,
}

#[derive(Default)]
pub(super) struct DebugLocals<'a> {
  slots: Vec<Vec<Local<'a>>>,
  loop_slots: Registers,
}

#[derive(Default)]
pub(super) struct DeclarationNames {
  reserved: HashSet<String>,
  slots: Registers,
  starts: HashMap<(usize, usize), String>,
  groups: HashMap<usize, Registers>,
  table_ends: HashMap<usize, usize>,
  inferred: HashMap<(*const Stmt, usize), String>,
  pub(super) receivers: HashSet<usize>,
}

impl<'a> DebugLocals<'a> {
  pub fn new(node: &Node<'a>) -> Self {
    let mut result = Self::default();
    for (r, name, start, end) in node.f.local_slots() {
      if let Some(name) = node.f.language.field_identifier(name) {
        if result.slots.len() <= r {
          result.slots.resize_with(r + 1, Vec::new);
        }
        result.slots[r].push(Local { name, start, end });
      }
    }
    if node.readable_syntax() && !result.slots.is_empty() {
      result.loop_slots = result.loop_bindings(node);
    }
    result
  }

  // Adjacent numeric and generic loops can use the same name at
  // different register offsets. A register used only by loop variables
  // needs no permanent name in the enclosing function.
  fn loop_bindings(&self, node: &Node) -> Registers {
    let Some(body) = node.body.as_ref() else {
      return Registers::EMPTY;
    };
    let mut headers = HashSet::new();
    Stmt::visit(body, |stmt| {
      let (first, count, start) = match stmt {
        Stmt::For(r, _, _, capture) => (*r, 1, capture.body_start),
        Stmt::Each(r, count, _, _, capture) => (*r, *count, capture.body_start),
        _ => return,
      };
      for r in first..first + count {
        headers.insert((r, start as u64));
      }
    });
    let mut slots = Registers::EMPTY;
    for (r, locals) in self
      .slots
      .iter()
      .enumerate()
      .skip(node.f.incoming_registers())
    {
      if !locals.is_empty()
        && !node.cells.contains(r)
        && !node.environments.contains(&Capture::Local(r))
        && locals.iter().all(|l| {
          headers.contains(&(r, l.start))
            && l.start < l.end
            && l.end <= node.f.code.len() as u64
            && node.f.language.can_bind(l.name)
        })
      {
        slots |= slot(r);
      }
    }
    slots
  }

  pub fn unique(&self, r: usize) -> Option<&'a str> {
    if self.loop_slots.contains(r) {
      return None;
    }
    let (first, rest) = self.slots.get(r)?.split_first()?;
    rest
      .iter()
      .all(|local| local.name == first.name)
      .then_some(first.name)
  }

  // Different source locals can occupy one slot in disjoint blocks.
  // Keep the names at their declaration points until a scope binds them.
  pub fn declarations(
    &self,
    node: &Node,
    reserved: HashSet<String>,
    inferred: hints::Inferred,
  ) -> Option<Rc<DeclarationNames>> {
    if !node.readable_syntax() {
      return None;
    }
    let mut names = DeclarationNames {
      reserved,
      inferred: inferred.locals,
      receivers: inferred.receivers,
      ..DeclarationNames::default()
    };
    for (r, locals) in self
      .slots
      .iter()
      .enumerate()
      .skip(node.f.incoming_registers())
    {
      if locals.is_empty()
        || node.cells.contains(r)
        || node.environments.contains(&Capture::Local(r))
      {
        continue;
      }
      let needs_name = self.unique(r).is_none();
      for local in locals {
        if local.start >= local.end
          || local.end > node.f.code.len() as u64
          || !node.f.language.can_bind(local.name)
        {
          continue;
        }
        let start = local.start as usize;
        *names.groups.entry(start).or_default() |= slot(r);
        if needs_name {
          names.slots |= slot(r);
          names.starts.insert((r, start), local.name.to_owned());
        }
      }
    }
    names.groups.retain(|_, slots| slots.count() > 1);
    names.table_initializers(&node.f.code, self.slots.len());
    (!names.starts.is_empty()
      || !names.groups.is_empty()
      || !names.inferred.is_empty()
      || !names.receivers.is_empty())
    .then(|| Rc::new(names))
  }
}

impl DeclarationNames {
  // An initializer can retain only the NEWTABLE site after the fields
  // have been folded. Track stores through the debug declaration point,
  // including the earlier tables of a simultaneous declaration.
  fn table_initializers(&mut self, code: &[Word], count: usize) {
    if self.starts.is_empty() {
      return;
    }
    let mut pending = vec![None; count];
    for (pc, &word) in code.iter().enumerate() {
      if word.extra().is_some() {
        continue;
      }
      let (op, r, ..) = fields(word);
      let end = pc + 1 + usize::from(word.has_extra());
      if let Some(table) = pending.get_mut(r) {
        match op {
          Op::NewTable => *table = Some((end, end)),
          Op::SetTable | Op::SetList => {
            if let Some((_, last)) = table {
              *last = end;
            }
          }
          _ => {}
        }
      }
      let mut finish = |r: usize| {
        if let Some((start, last)) = pending[r].take() {
          if last != start {
            self.table_ends.insert(start, last);
          }
        }
      };
      if let Some(group) = self.groups.get(&end) {
        for slot in group.iter() {
          finish(slot);
        }
      } else if self.starts.contains_key(&(r, end)) {
        finish(r);
      }
    }
  }

  pub(super) fn together(&self, slots: Registers, start: usize) -> bool {
    self.groups.get(&start) == Some(&slots)
  }

  // Globals, upvalues, helpers, and register defaults are reserved for
  // the entire function. A name chosen in a sibling scope is free again.
  fn bind(&self, regs: &mut [String], r: usize, name: &str) {
    if regs[r] != name {
      regs[r] = choose_name(name.to_owned(), |candidate| {
        !self.reserved.contains(candidate) && !regs.iter().any(|current| current == candidate)
      });
    }
  }

  // Lua records all the names in `local a, b = x, y` at the end of
  // the final write. The lifter can have separated those initializers
  // into nested scopes. Follow only contiguous writes to successive slots.
  fn initialized(
    &self,
    r: usize,
    pc: Option<&std::ops::Range<usize>>,
    mut rest: &[Stmt],
  ) -> Option<&String> {
    let complete = |end| self.table_ends.get(&end).copied().unwrap_or(end);
    let mut end = pc.map(|pc| complete(pc.end));
    let mut next = r + 1;
    loop {
      if let Some(name) = end.and_then(|end| self.starts.get(&(r, end))) {
        return Some(name);
      }
      while let [Stmt::Locals(locals, inner, _), ..] = rest {
        if !locals.contains(next) {
          return None;
        }
        rest = inner;
      }
      let [Stmt::Set(targets, _), tail @ ..] = rest else {
        return None;
      };
      let range = targets.range()?;
      if end.is_some_and(|end| range.start != end)
        || targets.is_empty()
        || !targets
          .iter()
          .enumerate()
          .all(|(i, t)| matches!(t, Expr::Reg(slot) if *slot == next + i))
      {
        return None;
      }
      end = Some(complete(range.end));
      next += targets.len();
      rest = tail;
    }
  }
}

pub(super) fn iterator_uses(body: &[Stmt]) -> Registers {
  body
    .iter()
    .fold(Registers::EMPTY, |r, stmt| r | stmt.free_registers())
}

impl Scope {
  // Lua resolves the entire initializer before bringing a local into
  // scope. Never reuse a global for a separate declaration and assignment.
  pub(super) fn name_global_aliases(&mut self, node: &Node, slots: Registers, stmt: &Stmt) {
    let Some(aliases) = self.aliases.as_ref() else {
      return;
    };
    let fresh = aliases.global_aliases & slots;
    if fresh == Registers::EMPTY {
      return;
    }
    let Stmt::Set(to, from) = stmt else { return };
    for (target, value) in to.iter().zip(from) {
      let (Expr::Reg(r), Expr::Global(k)) = (target, value) else {
        continue;
      };
      if !fresh.contains(*r) {
        continue;
      }
      let Some(name) = crate::ir::global_name(node.f, *k) else {
        continue;
      };
      if self.unread_names[*r].as_ref() != Some(&self.regs[*r])
        && name != "_ENV"
        && name != "_"
        && !super::RESERVED.contains(&name)
        && !self.regs.iter().any(|used| used == name)
        && !self.up.iter().any(|up| up.name() == name)
      {
        self.regs[*r] = name.to_owned();
      }
    }
  }

  pub(super) fn loop_role(&self, stmt: &Stmt, slot: usize) -> Option<&str> {
    self
      .declarations
      .as_ref()?
      .inferred
      .get(&(std::ptr::from_ref(stmt), slot))
      .map(String::as_str)
  }

  pub(super) fn name_index(
    &mut self,
    n: &Node,
    stmt: &Stmt,
    r: usize,
    body_start: usize,
    mode: NamingMode,
  ) {
    self.name_loop_bindings(slot(r), body_start);
    // A numeric loop can reuse an unrelated slot. Its index has a
    // fresh lifetime and only competes with names visible in its body.
    if n.readable_syntax()
      && n.f.locals.is_empty()
      && mode == NamingMode::Heuristic
      && !n.environments.contains(&Capture::Local(r))
    {
      let mut taken = self.loop_names(n);
      taken.remove(&self.regs[r]);
      let name = self.loop_role(stmt, r).unwrap_or("index");
      self.regs[r] = allocate(name.to_owned(), &mut taken);
    }
  }

  pub(super) fn name_loop_bindings(&mut self, slots: Registers, body_start: usize) {
    let Some(names) = &self.declarations else {
      return;
    };
    for r in (slots & names.slots).iter() {
      if let Some(name) = names.starts.get(&(r, body_start)) {
        names.bind(&mut self.regs, r, name);
      }
    }
  }

  pub(super) fn name_declarations(&mut self, mut slots: Registers, body: &[Stmt]) {
    let Some(names) = &self.declarations else {
      return;
    };
    // Only rebind newly declared locals. Assignments to a variable which
    // is already in scope must keep the spelling chosen at its declaration.
    if !names.inferred.is_empty() {
      if let Some(first) = body.first() {
        for r in slots.iter() {
          if let Some(name) = names.inferred.get(&(std::ptr::from_ref(first), r)) {
            // A scope-specific hint replaces the register's fallback.
            // Carry its unread marker through lexical name allocation.
            let unread = self.unread_names[r].as_ref() == Some(&self.regs[r]);
            let marked = (unread && !name.starts_with('_')).then(|| format!("_{name}"));
            names.bind(&mut self.regs, r, marked.as_deref().unwrap_or(name));
          }
        }
      }
      return;
    }
    slots &= names.slots;
    for (i, stmt) in body.iter().enumerate() {
      if slots == Registers::EMPTY {
        break;
      }
      let Stmt::Set(targets, values) = stmt else {
        break;
      };
      for target in targets.iter() {
        let Expr::Reg(r) = *target else { continue };
        if !slots.contains(r) {
          continue;
        }
        slots &= !slot(r);
        if let Some(name) = targets
          .declaration
          .and_then(|start| names.starts.get(&(r, start)))
          .or_else(|| {
            // A split nil declaration can lose its own instruction span.
            // A following initializer can still identify the whole group.
            let site = targets.range();
            if site.is_none() && !matches!(values.as_slice(), [Expr::Nil]) {
              return None;
            }
            names.initialized(r, site, &body[i + 1..])
          })
        {
          names.bind(&mut self.regs, r, name);
        }
      }
    }
  }
}

pub(super) struct AnalyzeLocalReads;

impl Analyze<&[Stmt]> for AnalyzeLocalReads {
  type Facts = Registers;

  fn analyze(&self, body: &[Stmt]) -> Registers {
    Self::block(body)
  }
}

impl AnalyzeLocalReads {
  pub fn suffix_reads(body: &[Stmt]) -> Vec<Registers> {
    body
      .iter()
      .rev()
      .scan(Registers::EMPTY, |reads, statement| {
        *reads |= Self::statement(statement);
        Some(*reads)
      })
      .collect()
  }

  fn block(body: &[Stmt]) -> Registers {
    body.iter().fold(Registers::EMPTY, |reads, stmt| {
      reads | Self::statement(stmt)
    })
  }

  fn statement(stmt: &Stmt) -> Registers {
    let block = Self::block;
    let read = Expr::reads;
    let values = |values: &[Expr]| values.iter().map(read).fold(Registers::EMPTY, |a, b| a | b);
    match stmt {
      Stmt::Set(targets, source) => {
        let target_reads = targets
          .iter()
          .filter(|target| !matches!(target, Expr::Reg(_) | Expr::RetainedLocal(_)))
          .map(read)
          .fold(Registers::EMPTY, |a, b| a | b);
        target_reads | values(source)
      }
      Stmt::Return { values: source, .. } => values(source),
      Stmt::Call { expression, .. } => read(expression),
      Stmt::List(table, _, source) => slot(*table) | values(source),
      Stmt::If(test, yes, no) => read(test) | block(yes) | block(no),
      Stmt::ElseIf(arms, tail) => arms.iter().fold(block(tail), |reads, (test, arm)| {
        reads | read(test) | block(arm)
      }),
      Stmt::For(_, bounds, body, _) | Stmt::Each(_, _, bounds, body, _) => {
        values(bounds) | block(body)
      }
      Stmt::Repeat(body, test, ..) => block(body) | read(test),
      Stmt::While(setup, test, body, _) => block(setup) | read(test) | block(body),
      Stmt::Locals(_, body, _) => block(body),
      Stmt::Break | Stmt::Label(_) | Stmt::Goto { .. } | Stmt::Empty | Stmt::Close { .. } => {
        Registers::EMPTY
      }
    }
  }
}
