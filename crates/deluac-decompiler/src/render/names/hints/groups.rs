//! Plan suffixes before printing the first declaration. Letters distinguish
//! overlapping bindings. Digits identify positions within one result list.
use super::{Assignment, Binding, Hint, Hints, Inferred, Stmt};
use crate::registers::Registers;
use crate::render::names::AnalyzeLocalReads;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

pub(super) struct Scope<'a> {
  body: &'a [Stmt],
  end: usize,
  reads: OnceCell<Registers>,
}

impl<'a> Scope<'a> {
  pub(super) fn new(body: &'a [Stmt], end: usize) -> Self {
    Self {
      body,
      end,
      reads: OnceCell::new(),
    }
  }

  // We need read information only if adding the unused marker could
  // hide another name. Use the same analysis as the lexical allocator.
  fn unread(&self, slot: usize) -> bool {
    !self
      .reads
      .get_or_init(|| AnalyzeLocalReads::block(self.body))
      .contains(slot)
  }
}

struct Name<'a> {
  binding: Binding,
  stem: &'a str,
  scope: &'a Scope<'a>,
  order: usize,
  result: Option<(*const Stmt, usize)>,
  position: Option<usize>,
  weaker: bool,
}

impl Name<'_> {
  fn same_call(&self, other: &Self) -> bool {
    matches!((self.result, other.result), (Some((a, _)), Some((b, _))) if a == b)
  }

  fn overlaps(&self, end: usize) -> bool {
    self.binding.owner.is_none() || self.order < end
  }

  fn visible_with(&self, other: &Self) -> bool {
    self.overlaps(other.scope.end) && other.overlaps(self.scope.end)
  }

  fn unread(&self) -> bool {
    !self.stem.starts_with('_') && self.scope.unread(self.binding.slot)
  }

  fn spelling(&self, letter: &str) -> String {
    match self.position {
      Some(i) => format!("{}_{letter}{}", self.stem, i + 1),
      None => format!("{}_{letter}", self.stem),
    }
  }
}

fn letters(mut index: usize) -> String {
  let mut result = String::new();
  loop {
    result.insert(0, char::from(b'a' + (index % 26) as u8));
    if index < 26 {
      return result;
    }
    index = index / 26 - 1;
  }
}

#[derive(Default)]
pub(super) struct Plan<'a> {
  locals: Vec<(Binding, &'a Assignment, bool)>,
}

impl<'a> Plan<'a> {
  pub(super) fn local(&mut self, binding: Binding, writes: &'a Assignment, weaker: bool) {
    self.locals.push((binding, writes, weaker));
  }

  pub(super) fn qualify(
    self,
    names: &mut Inferred,
    scopes: &HashMap<*const Stmt, Scope>,
    hints: &Hints,
    body: &[Stmt],
    reserved: &HashSet<String>,
  ) {
    let params = usize::from(hints.node.f.signature.parameters);
    let receiver = hints.receiver && names.defaults.get(&0).is_some_and(|name| name == "self");
    let frame = Scope::new(body, usize::MAX);
    let mut parts = Vec::new();
    for (&slot, stem) in &names.defaults {
      if slot < params && !(slot == 0 && receiver) {
        parts.push(Name {
          binding: Binding { owner: None, slot },
          stem,
          scope: &frame,
          order: 0,
          result: None,
          position: None,
          weaker: false,
        });
      }
    }
    for (binding, writes, weaker) in self.locals {
      let slot = binding.slot;
      let stem = match binding.owner {
        Some(first) => &names.locals[&(first, slot)],
        None => &names.defaults[&slot],
      };
      let position = match &writes.hint {
        Some(Hint::Component(base, index)) if stem == base => Some(*index),
        _ => None,
      };
      parts.push(Name {
        binding,
        stem,
        scope: binding
          .owner
          .and_then(|first| scopes.get(&first))
          .unwrap_or(&frame),
        order: writes.order,
        result: writes.result.map(|index| (writes.first, index)),
        position,
        weaker,
      });
    }
    if parts.is_empty() {
      return;
    }
    parts.sort_unstable_by_key(|part| (part.order, part.binding.slot));
    for (binding, name) in suffixes(&mut parts, reserved, receiver) {
      names.insert(binding, name);
    }
  }
}

// Mark both sides of a conflict, including the first occurrence. Frame
// defaults occupy the whole function, even before their first write.
fn conflicts(groups: &[&[Name]]) -> Vec<bool> {
  let mut repeated = vec![false; groups.len()];
  let mut previous = HashMap::<&str, (usize, usize)>::new();
  for frame in [true, false] {
    for (index, group) in groups.iter().enumerate() {
      for part in group.iter().filter(|p| p.binding.owner.is_none() == frame) {
        if part.weaker {
          // A generic role must leave a field or import its natural name.
          repeated[index] = true;
          continue;
        }
        let last = previous.entry(part.stem).or_insert((index, part.scope.end));
        if last.0 != index && part.overlaps(last.1) {
          repeated[last.0] = true;
          repeated[index] = true;
        }
        // The longest enclosing scope can overlap multiple siblings.
        if last.1 < part.scope.end {
          *last = (index, part.scope.end);
        }
      }
    }
  }
  repeated
}

fn suffixes<'a>(
  parts: &mut [Name<'a>],
  reserved: &HashSet<String>,
  receiver: bool,
) -> Vec<(Binding, String)> {
  // A declared _x can also be the spelling of an unread x. Count both
  // in the same series only when the unused marker could make them equal.
  let stems: HashSet<_> = parts.iter().map(|p| p.stem).collect();
  let mut unread = HashSet::new();
  if stems.iter().any(|s| s.starts_with('_')) {
    unread.extend(parts.iter().filter(|p| p.unread()).map(|p| p.stem));
  }
  let series = |stem: &'a str| {
    stem
      .strip_prefix('_')
      .filter(|s| unread.contains(s))
      .unwrap_or(stem)
  };
  // Distinct declared roles already explain a result list. If a header
  // repeats a role, disambiguate just those slots by their real positions.
  for group in parts.chunk_by_mut(|a, b| a.same_call(b)) {
    for i in 0..group.len() {
      if group
        .iter()
        .enumerate()
        .any(|(j, p)| i != j && series(p.stem) == series(group[i].stem))
      {
        group[i].position = group[i].result.map(|(_, i)| i);
      }
    }
  }

  // Treat names such as width_a as literal hints. Never recover the
  // base or the position by parsing a suffix out of an identifier.
  let marked: HashSet<_> = reserved
    .iter()
    .map(String::as_str)
    .chain(stems.iter().copied())
    .filter_map(|name| name.strip_prefix('_'))
    .collect();
  let literal = |part: &Name, candidate: &str| {
    stems.contains(candidate)
      && parts
        .iter()
        .any(|other| other.stem == candidate && part.visible_with(other))
  };
  let blocked = |part: &Name, candidate: &str| {
    if reserved.contains(candidate) || receiver && candidate == "self" {
      return true;
    }
    if candidate != part.stem
      && (literal(part, candidate)
        || candidate
          .strip_prefix('_')
          .is_some_and(|s| unread.contains(s) && literal(part, s)))
    {
      return true;
    }
    if marked.contains(candidate) && part.unread() {
      let name = format!("_{candidate}");
      return reserved.contains(&name) || literal(part, &name);
    }
    false
  };

  let groups: Vec<_> = parts.chunk_by(|a, b| a.same_call(b)).collect();
  let repeated = conflicts(&groups);

  // Keep the end of each letter's lifetime. A later call starts after
  // the last live letter, even if the earlier call had to skip a name.
  let mut used = HashMap::<&str, Vec<usize>>::new();
  let mut changes = Vec::new();
  for (group, repeat) in groups.into_iter().zip(repeated) {
    let mut label = String::new();
    let repeat = repeat
      || group.iter().any(|part| match part.position {
        Some(_) => blocked(part, &part.spelling("")),
        None => blocked(part, part.stem),
      });
    if repeat {
      // A collision on any member disqualifies the letter for the entire call.
      let first = group
        .iter()
        .filter_map(|part| {
          used
            .get(series(part.stem))?
            .iter()
            .rposition(|&end| part.overlaps(end))
        })
        .max()
        .map_or(0, |last| last + 1);
      for n in first.. {
        label = letters(n);
        if group
          .iter()
          .all(|part| !blocked(part, &part.spelling(&label)))
        {
          for part in group {
            let ends = used.entry(series(part.stem)).or_default();
            ends.resize(ends.len().max(n + 1), 0);
            ends[n] = ends[n].max(part.scope.end);
          }
          break;
        }
      }
    }
    for part in group {
      if repeat || part.position.is_some() {
        changes.push((part.binding, part.spelling(&label)));
      }
    }
  }
  changes
}
