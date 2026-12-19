//! Track stable local values between original instruction positions.
use crate::bytecode::Operation;
use crate::ir::Lift;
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
    sites.values.retain_mut(|binding| {
      binding.value = Value::Copy(binding.register);
      binding.literal_site.is_some()
    });
    sites
  }

  pub(super) fn forget(&mut self, written: Registers) {
    if written != Registers::EMPTY {
      self.values.retain(|b| {
        !written.contains(b.register)
          && !matches!(b.value, Value::Copy(src) if written.contains(src))
      });
    }
  }

  pub(super) fn before_store(&mut self, lift: &Lift<'_>, pc: usize) {
    self.advance(lift, pc);
    self.next = pc + 1;
  }

  pub(super) fn advance(&mut self, lift: &Lift<'_>, end: usize) {
    if !self.values.is_empty() {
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
