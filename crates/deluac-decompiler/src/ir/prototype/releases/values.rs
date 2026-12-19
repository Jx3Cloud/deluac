//! Track stable local values between original instruction positions.
use crate::bytecode::Operation;
use crate::func::Constant;
use crate::ir::{Expr, Lift};
use crate::registers::Registers;
use std::collections::BTreeMap;

// A constant index keeps the original number subtype, sign and bits.
// Copy(r) refers to the current contents of the source slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Value {
  Nil,
  Bool(bool),
  Constant(usize),
  Copy(usize),
}

impl Value {
  pub(super) fn literal(expr: &Expr, constants: &[Constant]) -> Option<Self> {
    match *expr {
      Expr::Nil => Some(Self::Nil),
      Expr::Bool(b) => Some(Self::Bool(b)),
      Expr::K(k) => Some(match constants.get(k)? {
        Constant::Nil => Self::Nil,
        Constant::Bool(b) => Self::Bool(*b),
        _ => Self::Constant(k),
      }),
      _ => None,
    }
  }
}

#[derive(Clone, Copy)]
struct Binding {
  register: usize,
  value: Value,
  literal_site: Option<usize>,
}

#[derive(Clone, Default)]
pub(super) struct Known {
  values: Vec<Binding>,
  next: usize,
  truthy: Registers,
  falsy: Registers,
}

impl Known {
  fn binding(&self, r: usize) -> Option<Binding> {
    self.values.iter().find(|b| b.register == r).copied()
  }

  pub(super) fn value(&self, r: usize) -> Value {
    self.binding(r).map_or(Value::Copy(r), |b| b.value)
  }

  pub(super) fn resolve(&self, value: Value) -> Value {
    match value {
      Value::Copy(source) => self.value(source),
      value => value,
    }
  }

  pub(super) fn literal_site(&self, r: usize) -> Option<usize> {
    self.binding(r)?.literal_site
  }

  pub(super) fn store(&mut self, register: usize, value: Value, literal_site: Option<usize>) {
    self.forget(crate::registers::slot(register));
    self.values.push(Binding {
      register,
      value,
      literal_site,
    });
  }

  pub(super) fn truth(&self, value: Value, constants: &[Constant]) -> Option<bool> {
    match value {
      Value::Nil => Some(false),
      Value::Bool(b) => Some(b),
      Value::Constant(k) => Some(constants.get(k)?.is_truthy_literal()),
      Value::Copy(r) if self.truthy.contains(r) => Some(true),
      Value::Copy(r) if self.falsy.contains(r) => Some(false),
      Value::Copy(_) => None,
    }
  }

  pub(super) fn assume_truth(&mut self, register: usize, truth: bool) {
    if let Value::Copy(r) = self.value(register) {
      let bit = crate::registers::slot(r);
      if truth {
        self.truthy |= bit;
        self.falsy &= !bit;
      } else {
        self.falsy |= bit;
        self.truthy &= !bit;
      }
    }
  }

  pub(super) fn assume(&mut self, r: usize, value: Value) {
    let Value::Copy(source) = self.value(r) else {
      return;
    };
    for binding in &mut self.values {
      if binding.value == Value::Copy(source) {
        binding.value = value;
      }
    }
    if self.binding(source).is_none() {
      self.values.push(Binding {
        register: source,
        value,
        literal_site: None,
      });
    }
  }

  // A layout-preserving retry can still discard a dead scalar store.
  // Keep only the evidence that an earlier literal occupies this slot.
  // Forget its value so both arms of a live test cannot disappear just
  // because they repeat the same assignment.
  pub(super) fn literal_sites(&self) -> Self {
    let mut sites = self.clone();
    sites.truthy = Registers::EMPTY;
    sites.falsy = Registers::EMPTY;
    sites.values.retain_mut(|binding| {
      binding.value = Value::Copy(binding.register);
      binding.literal_site.is_some()
    });
    sites
  }

  pub(super) fn forget(&mut self, written: Registers) {
    if written != Registers::EMPTY {
      self.truthy &= !written;
      self.falsy &= !written;
      self.values.retain(|b| {
        !written.contains(b.register)
          && !matches!(b.value, Value::Copy(src) if written.contains(src))
      });
    }
  }

  fn slots(&self) -> Registers {
    self
      .values
      .iter()
      .fold(self.truthy | self.falsy, |slots, binding| {
        slots | crate::registers::slot(binding.register)
      })
  }

  // Meet the two states at the first use following a branch. Both
  // arms can write identical values, or different values with the
  // same truthiness. Do not turn a local ending in each arm into a
  // fact about a new declaration reusing its slot after the join.
  pub(super) fn join(
    &mut self,
    lift: &Lift<'_>,
    mut yes: Self,
    mut other: Option<Self>,
    pc: usize,
    declared: Registers,
  ) {
    let common = yes.slots() & other.as_ref().unwrap_or(&yes).slots();
    if common == Registers::EMPTY {
      return;
    }
    let outer = self.slots() | lift.live_at(pc) | declared;
    let common = common & outer;
    if common == Registers::EMPTY {
      return;
    }
    yes.advance(lift, pc);
    if let Some(no) = &mut other {
      no.advance(lift, pc);
    }
    let no = other.as_ref().unwrap_or(&yes);
    self.advance(lift, pc);
    for r in common.iter() {
      let a = yes.value(r);
      let b = no.value(r);
      if a == b
        && a != self.value(r)
        && !matches!(a, Value::Copy(src) if src == r || !outer.contains(src))
      {
        self.store(r, a, None);
      } else if let Some(truth) = yes.truth(a, &lift.f.constants) {
        if no.truth(b, &lift.f.constants) == Some(truth) {
          self.assume_truth(r, truth);
        }
      }
    }
  }

  pub(super) fn before_store(&mut self, lift: &Lift<'_>, pc: usize) {
    self.advance(lift, pc);
    self.next = pc + 1;
  }

  pub(super) fn advance(&mut self, lift: &Lift<'_>, end: usize) {
    if !self.values.is_empty() || self.truthy | self.falsy != Registers::EMPTY {
      self.forget(intervening_writes(lift, self.next, end).unwrap_or(Registers::ALL));
    }
    self.next = end;
  }
}

// A folded operand can still reuse a slot. Include every instruction
// on a path to the next store, but ignore writes on paths that exit or
// go to a different arm. At each join take the union of possible writes.
fn intervening_writes(lift: &Lift<'_>, mut pc: usize, end: usize) -> Option<Registers> {
  let mut pending = BTreeMap::new();
  let mut writes = Registers::EMPTY;
  while pc < end {
    writes |= pending.remove(&pc).unwrap_or_default();
    let step = lift.graph.at(pc)?;
    match step.operation {
      Operation::Call { callee: base, .. }
      | Operation::IteratorStep { base, .. }
      | Operation::Close(base) => writes |= !Registers::below(base),
      _ => {}
    }
    if let Some(direct) = step.fallthrough_writes() {
      writes |= direct;
      pc = step.end;
      continue;
    }
    for &(next, changed) in step.flow.successors.iter().flatten() {
      if next <= pc {
        return None;
      }
      if next <= end {
        *pending.entry(next).or_insert(Registers::EMPTY) |= writes | changed;
      }
    }
    (pc, writes) = pending.pop_first()?;
  }
  (pc == end).then(|| writes | pending.remove(&pc).unwrap_or_default())
}
