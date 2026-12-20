//! Preserve the instruction range and operand slots of a write through substitution.
use super::{Condition, Expr, Lift, ReferenceFrame, Stmt};
use crate::bytecode::{InstructionGraph, Operand, Operation, Store, Word};
use crate::registers::{slot, Registers};
use std::ops::{Deref, Range};

// Standalone expression probes have no instruction layout. In a
// full function both targets can inspect the original operands, and
// readable output also tracks references visible through callbacks.
#[derive(Clone, Copy, Default)]
pub(crate) struct EvaluationLayout<'a> {
  instructions: Option<(&'a InstructionGraph<'a>, &'a [Word])>,
  schedule: Option<&'a super::LoweringSchedule<'a>>,
  pub frames: &'a [ReferenceFrame],
  // Call bases where saving the receiver before a field lookup
  // cannot displace an older object visible to __index.
  pub method_bases: Registers,
}

impl Lift<'_> {
  pub(super) fn evaluation_layout<'a>(
    &'a self,
    frames: &'a [ReferenceFrame],
    method_bases: Registers,
  ) -> EvaluationLayout<'a> {
    EvaluationLayout {
      instructions: Some((&self.graph, &self.f.code)),
      schedule: self.lowering.get().map(AsRef::as_ref),
      frames,
      method_bases,
    }
  }
}

#[cfg(all(test, feature = "lua51"))]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LocalAttribute {
  Const,
  Close,
}

#[derive(Clone, Debug)]
pub(crate) struct AssignmentTargets {
  expressions: Vec<Expr>,
  origin: Option<WriteOrigin>,
  // Sites of equal scalar stores combined across alternatives or
  // covered by a dominating write. Other tests can lie between them.
  pub(super) shared_stores: Vec<usize>,
  // An unread nil declaration replaced by this write can precede the
  // instructions that compute its value. Keep both positions distinct.
  pub declaration: Option<usize>,
  pub attributes: Vec<(usize, LocalAttribute)>,
  pub declares_globals: bool,
}

#[derive(Clone, Debug)]
pub(super) struct WriteOrigin {
  // The final instruction or the group of tests that delivered the value.
  pub(super) instructions: Range<usize>,
  // Operand slots whose old values are no longer observable after the write.
  pub(super) inputs: Registers,
}

// A single instruction (SELF, LOADNIL) may initialize several slots.
// Only a second write to the same slot proves duplication.
pub(super) fn copies_assignment(body: &[Stmt]) -> bool {
  use std::collections::HashSet;
  let mut seen = HashSet::new();
  Stmt::any_in(body, |stmt| {
    let Stmt::Set(to, _) = stmt else {
      return false;
    };
    to.range().is_some_and(|pc| {
      to.iter()
        .any(|dest| matches!(dest,Expr::Reg(r) if !seen.insert((pc.start,*r))))
    })
  })
}

impl PartialEq for AssignmentTargets {
  fn eq(&self, other: &Self) -> bool {
    self.expressions == other.expressions
      && self.attributes == other.attributes
      && self.declares_globals == other.declares_globals
  }
}

impl Deref for AssignmentTargets {
  type Target = [Expr];

  fn deref(&self) -> &[Expr] {
    self.as_slice()
  }
}

impl AssignmentTargets {
  // A field in a fresh constructor has no __newindex observer.
  // Use the lowering schedule for long runs and the already lifted
  // records when a control-flow boundary interrupted the run.
  pub(crate) fn initializes_record(&self, layout: EvaluationLayout<'_>, prefix: &[Stmt]) -> bool {
    let [Expr::Field(receiver, _)] = self.as_slice() else {
      return false;
    };
    let (Expr::Reg(table) | Expr::RetainedLocal(table)) = **receiver else {
      return false;
    };
    self
      .range()
      .and_then(|span| span.end.checked_sub(1))
      .is_some_and(|pc| {
        layout
          .schedule
          .is_some_and(|schedule| schedule.may_initialize_record(pc))
      })
      || super::constructors::remaining_record_fields(prefix, table).is_some_and(|n| n > 0)
  }

  pub fn closing_slot(&self) -> Option<usize> {
    self
      .attributes
      .iter()
      .find_map(|&(slot, attr)| (attr == LocalAttribute::Close).then_some(slot))
  }

  pub fn as_slice(&self) -> &[Expr] {
    &self.expressions
  }

  pub fn as_mut_slice(&mut self) -> &mut [Expr] {
    &mut self.expressions
  }

  // Splitting or joining whole stores breaks the one-to-one correspondence.
  pub fn regroup(&mut self) -> &mut Vec<Expr> {
    self.origin = None;
    self.shared_stores.clear();
    self.declaration = None;
    &mut self.expressions
  }

  pub(crate) fn range(&self) -> Option<&Range<usize>> {
    Some(&self.origin.as_ref()?.instructions)
  }

  // The compiler prepares the table and its key before the RHS.
  // A value already below a computed key cannot be a temporary
  // allocated by the RHS of this field assignment.
  pub(crate) fn stores_below_key(&self, layout: EvaluationLayout<'_>, source: usize) -> bool {
    let Some((graph, _)) = layout.instructions else {
      return false;
    };
    let Some(store) = self
      .range()
      .and_then(|span| span.end.checked_sub(1))
      .and_then(|pc| graph.at(pc))
    else {
      return false;
    };
    let (key, value) = match store.operation {
      Operation::Store(
        Store::Field { key, value, .. } | Store::UpvalueField { key, value, .. },
      ) => (key, value),
      _ => return false,
    };
    value == Operand::Register(source) && matches!(key, Operand::Register(k) if k > source)
  }

  // Both operands of a comparison can use temporaries. A later
  // operand above the result does not establish where setup began.
  pub(crate) fn first_operand_slot(&self, layout: EvaluationLayout<'_>) -> Option<usize> {
    let (graph, code) = layout.instructions?;
    let range = self.range()?;
    let (pc, r) = range
      .clone()
      .find_map(|pc| graph.value_destination(pc).map(|r| (pc, r)))?;
    // A normalized GETTABUP can hide a receiver loaded before
    // its key. That receiver can occupy the result slot itself.
    if pc + 2 == range.end {
      if let Some(receiver) = code.get(pc + 1)?.upvalue_receiver() {
        if graph.at(pc + 1)?.flow.reads.contains(r) {
          return Some(receiver);
        }
      }
    }
    (range.len() == 1
      || !matches!(self.as_slice(), [Expr::Reg(dst)] if *dst == r)
      || (pc + 1..range.end).any(|later| graph.at(later).is_some_and(|s| s.flow.reads.contains(r))))
    .then_some(r)
  }

  pub fn instructions<'a>(&self, code: &'a [Word]) -> Option<&'a [Word]> {
    code.get(self.range()?.clone())
  }

  // Reuse at the same base proves that lower address slots remain
  // locals. Substituting their definitions would release them early.
  pub(super) fn retain_address_bindings(&mut self, base: usize) {
    for target in self.as_mut_slice() {
      let Expr::Field(table, key) = target else {
        continue;
      };
      for operand in [table.as_mut(), key.as_mut()] {
        if let Expr::Reg(r) = operand {
          if *r < base {
            *operand = Expr::RetainedLocal(*r);
          }
        }
      }
    }
  }

  // Once substitution removes the last read of an input, the assignment
  // can use its slot as a temporary. Surviving reads must be below it.
  pub fn temporary_base(&self, values: &[Expr]) -> Option<usize> {
    let origin = self.origin.as_ref()?;
    let mut reads = Registers::EMPTY;
    for expr in self
      .iter()
      .filter(|t| !matches!(t, Expr::Reg(_)))
      .chain(values)
    {
      reads |= expr.reads();
    }
    let base = (origin.inputs & !reads).iter().next()?;
    if self
      .iter()
      .any(|target| matches!(target, Expr::Reg(dst) if *dst > base))
    {
      return None;
    }
    (reads & !Registers::below(base) == Registers::EMPTY).then_some(base)
  }
}

impl Stmt {
  pub(crate) fn assign(targets: Vec<Expr>, values: Vec<Expr>) -> Self {
    Self::Set(
      AssignmentTargets {
        expressions: targets,
        origin: None,
        shared_stores: Vec::new(),
        declaration: None,
        attributes: Vec::new(),
        declares_globals: false,
      },
      values,
    )
  }

  // The caller has proved the two actions equal. Keep the other
  // release site only for a single, direct literal in the same slot.
  pub(crate) fn share_store(&mut self, other: &Stmt) {
    let (Self::Set(to, values), Self::Set(from, _)) = (self, other) else {
      return;
    };
    if !matches!(to.as_slice(), [Expr::Reg(_)])
      || !matches!(values.as_slice(), [Expr::K(_) | Expr::Bool(_) | Expr::Nil])
      || to.declaration.is_some()
      || from.declaration.is_some()
    {
      return;
    }
    let Some(span) = from.range().filter(|r| r.len() == 1) else {
      return;
    };
    to.shared_stores.push(span.start);
    to.shared_stores.extend_from_slice(&from.shared_stores);
  }

  // Only adjacent producers belong to the consumer's instruction range.
  // The consumer still decides which inputs can become temporaries.
  pub(crate) fn absorb_write(&mut self, producer: &Stmt) {
    let Self::Set(from, _) = producer else { return };
    let Some(source) = from.range() else { return };
    let outputs = || match from.as_slice() {
      [Expr::Reg(r)] => slot(*r),
      _ => Registers::EMPTY,
    };
    let target = match self {
      Self::If(test, ..) => {
        test.absorb_producer(source, outputs());
        return;
      }
      Self::ElseIf(arms, _) => {
        if let Some((test, _)) = arms.first_mut() {
          test.absorb_producer(source, outputs());
        }
        return;
      }
      Self::Set(to, _) => to.origin.as_mut().map(|o| &mut o.instructions),
      Self::Return {
        site: Some(site), ..
      } => Some(&mut site.instructions),
      _ => None,
    };
    if let Some(range) = target {
      if source.end == range.start {
        range.start = source.start;
      }
    }
  }

  pub(crate) fn assigned_choice(
    dst: usize,
    value: Expr,
    condition: &Condition,
    arms: [&[Stmt]; 2],
  ) -> Self {
    let mut write = Self::assign(vec![Expr::Reg(dst)], vec![value]);
    if let Some(origin) = condition.write_origin(dst, arms) {
      write = write.with_write_origin(origin);
    }
    write
  }

  // Calls and constructors carry their allocation in the expression.
  // Keep their position for consumers that also absorb these operands.
  pub(super) fn at_operands(mut self, instructions: Range<usize>) -> Self {
    if let Self::Set(targets, _) = &mut self {
      targets.origin.get_or_insert(WriteOrigin {
        instructions,
        inputs: Registers::EMPTY,
      });
    }
    self
  }

  pub(super) fn with_write_origin(mut self, origin: WriteOrigin) -> Self {
    if let Self::Set(targets, _) = &mut self {
      targets.origin = Some(origin);
    }
    self
  }
}

impl Lift<'_> {
  pub(super) fn write_origin(
    &self,
    instructions: Range<usize>,
    inputs: Registers,
    result: Option<usize>,
  ) -> WriteOrigin {
    // An in-place write kills the original value even when the result is live.
    let outputs = result.map_or(Registers::EMPTY, slot);
    let live = self.live_at(instructions.end) & !outputs;
    let mut exposed = self.captured_at(instructions.start);
    if instructions.end < self.f.code.len() {
      exposed |= self.captured_at(instructions.end);
    }
    WriteOrigin {
      instructions,
      inputs: inputs & !(live | exposed),
    }
  }

  pub(super) fn track_choice(&self, instructions: Range<usize>, statement: Stmt) -> Stmt {
    let Stmt::Set(targets, _) = &statement else {
      return statement;
    };
    let result = match targets.as_slice() {
      [Expr::Reg(result)] => Some(*result),
      [_] => None,
      _ => return statement,
    };
    let mut inputs = targets
      .origin
      .as_ref()
      .map_or(Registers::EMPTY, |site| site.inputs);
    let mut prepared = Registers::EMPTY;
    for step in self.graph.lift_block(instructions.clone()) {
      let Ok(step) = step else { return statement };
      let Some(node) = self.graph.at(step.pc) else {
        return statement;
      };
      // A literal jump can bypass the only use of an operand slot.
      // Keep the inputs prepared by the expression itself as well as
      // the explicit tests and callees.
      inputs |= node.flow.reads & prepared;
      prepared |= node.possible_writes();
      match step.operation {
        Operation::Call { callee, .. } => inputs |= slot(callee),
        Operation::Test(_) | Operation::TestSet(_) => inputs |= node.flow.reads,
        _ => {}
      }
    }
    let origin = self.write_origin(instructions, inputs, result);
    statement.with_write_origin(origin)
  }

  pub(super) fn track_write(&self, pc: usize, statement: Stmt) -> Stmt {
    let Some(instruction) = self.graph.at(pc) else {
      return statement;
    };
    statement.with_write_origin(self.write_origin(
      pc..instruction.end,
      instruction.flow.reads,
      instruction.value_destination(),
    ))
  }
}
