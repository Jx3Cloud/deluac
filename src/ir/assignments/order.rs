//! Preserve staged values when inlining would change reference order.

use crate::bytecode::{InstructionFlow, Op, Operand, Operation, Store};
use crate::ir::constructors::remaining_record_fields;
use crate::ir::{Expr, Lift, Stmt};
use crate::pass::Analyze;
use crate::registers::{range, slot, Registers};
use crate::source::OptimizationLevel;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
enum NameTable {
  Constants,
  Upvalues,
}

struct TargetReference<'a> {
  table: NameTable,
  index: usize,
  first: usize,
  references: &'a [usize],
}

impl<'a> TargetReference<'a> {
  fn new(lift: &'a Lift<'_>, store: Store) -> Option<Self> {
    let refs = lift.first_references();
    let (table, index, references) = match store {
      Store::Global { name, .. } => (NameTable::Constants, name, &refs.constants),
      Store::Field { key, .. } | Store::UpvalueField { key, .. } => {
        (NameTable::Constants, key.constant()?, &refs.constants)
      }
      Store::Upvalue { index, .. } => (NameTable::Upvalues, index, &refs.upvalues),
    };
    Some(Self {
      table,
      index,
      first: *references.get(index)?,
      references,
    })
  }

  fn at(lift: &'a Lift<'_>, pc: usize) -> Option<Self> {
    let Operation::Store(store) = lift.graph.at(pc)?.operation else {
      return None;
    };
    Self::new(lift, store)
  }
}

// Lua resolves targets from left to right and performs the stores in
// reverse. New names in increasing order cannot belong to one assignment.
pub(super) fn starts_new_assignment(lift: &Lift<'_>, current: usize, next: usize) -> bool {
  let new_name = |pc| TargetReference::at(lift, pc).filter(|name| name.first == pc);
  matches!((new_name(current), new_name(next)), (Some(a), Some(b)) if a.table == b.table && a.index < b.index)
}

pub(super) fn target_precedes_operand(
  lift: &Lift<'_>,
  store: usize,
  operand: Range<usize>,
) -> bool {
  TargetReference::at(lift, store).is_some_and(|name| {
    name.table == NameTable::Constants
      && name.first == store
      && name.references[name.index + 1..]
        .iter()
        .any(|pc| operand.contains(pc))
  })
}

// The assignment can already be grouped while the first test of its
// RHS still refers to an earlier statement. If the test introduced a
// name before a new assignment key, it declared a local of its own.
pub(super) fn retain_choice_input(
  prefix: &[Stmt],
  targets: &[Expr],
  values: &mut [Expr],
  references: &[usize],
  first: usize,
) {
  let (Some(Stmt::Set(to, _)), Some(Expr::Binary("or" | "and", test, _, _))) =
    (prefix.last(), values.first_mut())
  else {
    return;
  };
  let (Expr::Reg(input), Some(setup)) = (test.as_ref(), to.range()) else {
    return;
  };
  let follows_setup = |target: &Expr| {
    let name = match target {
      Expr::Field(_, key) => key.as_ref(),
      Expr::Global(_) => target,
      _ => return false,
    };
    matches!(name, Expr::K(k) | Expr::Global(k)
      if references.get(*k).is_some_and(|&pc| pc >= first)
        && references[..*k].iter().any(|at| setup.contains(at)))
  };
  if to.as_slice() == [Expr::Reg(*input)] && targets.iter().any(follows_setup) {
    **test = Expr::RetainedLocal(*input);
  }
}

pub(super) struct AnalyzeParallelNameOrder;

impl Analyze<(&Lift<'_>, Range<usize>)> for AnalyzeParallelNameOrder {
  type Facts = bool;

  fn analyze(&self, (lift, assignment): (&Lift<'_>, Range<usize>)) -> bool {
    let mut constant = None;
    let mut upvalue = None;
    for pc in assignment.clone() {
      let Some(target) = TargetReference::at(lift, pc) else {
        continue;
      };
      let index = target.index;
      let previous = match target.table {
        NameTable::Constants => &mut constant,
        NameTable::Upvalues => &mut upvalue,
      };
      // Targets precede the RHS in source, even when their constants
      // first appear in an operand that reads the same field, or in the
      // store after the values are loaded.
      let target_precedes_values = target.table == NameTable::Constants
        && target.first <= pc
        && target.references[index + 1..]
          .iter()
          .any(|at| (assignment.start..target.first).contains(at));
      if target_precedes_values
        || target.first == pc && previous.is_some_and(|higher| higher > index)
      {
        return true;
      }
      if target.first == pc {
        *previous = Some(index);
      }
    }
    false
  }
}

pub(in crate::ir) struct AnalyzeStoredValueOrder {
  pub start: usize,
  pub store_pc: usize,
  pub value_start: Option<usize>,
}

// A direct assignment interns its target before the RHS. A smaller
// reference index first used in the value proves it was evaluated separately.
fn references_before_store<'a>(
  lift: &'a Lift<'_>,
  store: Store,
  pc: usize,
) -> Option<(usize, &'a [usize])> {
  let target = TargetReference::new(lift, store)?;
  let Operand::Register(source) = store.value() else {
    return None;
  };
  // The target name can first appear in a lookup inside the RHS itself.
  // The dependency walk still requires a lower index in that same value.
  let read_before_write = target.first < pc
    && matches!(store, Store::Field { .. })
    && matches!(lift.ins(target.first),Some((Op::GetTable, into, _, key,..)) if into >= source && key == Operand::RK_LIMIT + target.index);
  ((target.first == pc || read_before_write)
    && store.target_reads() & !Registers::below(source) == Registers::EMPTY)
    .then_some((source, &target.references[..target.index]))
}

pub(in crate::ir) fn ordered_store_source(lift: &Lift<'_>, value: Range<usize>) -> Option<usize> {
  let Operation::Store(store) = lift.graph.lift(value.end).ok()?.operation else {
    return None;
  };
  let (source, preceding) = references_before_store(lift, store, value.end)?;
  preceding
    .iter()
    .any(|at| value.contains(at))
    .then_some(source)
}

impl AnalyzeStoredValueOrder {
  // The target of a direct field assignment is resolved before the
  // call's operands. A lower upvalue index first used in those operands
  // proves the result was stored separately, even across argument branches.
  fn call_before_receiver(&self, lift: &Lift<'_>, store: Store) -> Option<usize> {
    let Store::UpvalueField { index, key, value } = store else {
      return None;
    };
    let call = self.store_pc.checked_sub(1)?;
    let (Op::Call, source, _, 2, _) = lift.ins(call)? else {
      return None;
    };
    let refs = &lift.first_references().upvalues;
    if refs.get(index) != Some(&self.store_pc) {
      return None;
    }
    // For a computed key the receiver must precede even the lookup
    // of the callee. Follow the key back through field and method reads.
    if key == Operand::Register(source) {
      return self.ordered_operand(lift, source, &refs[..index], false);
    }
    if value != Operand::Register(source) {
      return None;
    }
    let first = (self.start..call)
      .rev()
      .find(|&pc| lift.graph.value_destination(pc) == Some(source))?;
    (refs[..index].iter().any(|at| (first..call).contains(at))
      && !lift.has_external_entry(first, self.store_pc + 1))
    .then_some(source)
  }

  // A branch can split the setup of a record into several basic blocks.
  // A key first used inside that record must precede a later store's name.
  // If larger indices were used earlier, the name might already belong
  // to an enclosing constructor, so its instruction order is inconclusive.
  fn record_before_target(&self, lift: &Lift<'_>, base: usize, preceding: &[usize]) -> bool {
    let Some(last) = self.store_pc.checked_sub(1) else {
      return false;
    };
    let Ok(field) = lift.graph.lift(last) else {
      return false;
    };
    let Operation::Store(Store::Field {
      table,
      key: Operand::Constant(key),
      ..
    }) = field.operation
    else {
      return false;
    };
    let Some(&first) = preceding.get(key) else {
      return false;
    };
    if table != base
      || first <= self.start
      || first > last
      || lift.first_constant_references()[preceding.len() + 1..]
        .iter()
        .any(|&pc| pc < self.store_pc)
    {
      return false;
    }
    (self.start..last)
      .rev()
      .find(|&pc| lift.graph.value_destination(pc) == Some(base))
      .is_some_and(|pc| {
        pc < first && matches!(lift.ins(pc), Some((Op::NewTable, ..)))
        // A lower key might have been reserved by an outer table
        // before this record started. Its later use proves no order.
        && preceding[key+1..].iter().all(|&reference| reference >= pc)
      })
  }
}

// Reading a field of a retained local establishes that the table was
// already bound before the RHS constructed its own tables. Stop when
// the slot changes owners, using the same window as remaining_record_fields.
fn reads_bound_table(body: &[Stmt], table: usize) -> bool {
  for stmt in body.iter().rev().take(64) {
    let Stmt::Set(targets, values) = stmt else {
      continue;
    };
    if targets
      .iter()
      .any(|target| matches!(target, Expr::Reg(slot) | Expr::RetainedLocal(slot) if *slot == table))
    {
      break;
    }
    if matches!(values.as_slice(), [Expr::Field(receiver, _)]
      if matches!(receiver.as_ref(), Expr::RetainedLocal(slot) if *slot == table))
    {
      return true;
    }
  }
  false
}

impl Analyze<(&Lift<'_>, Store, &[Stmt])> for AnalyzeStoredValueOrder {
  type Facts = Option<usize>;

  fn analyze(&self, (lift, store, body): (&Lift<'_>, Store, &[Stmt])) -> Self::Facts {
    if lift.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    // A wide field key loaded above the value just before SETTABLE
    // came after the value was initialized. Inlining that value would
    // evaluate the key first and exchange the operand slots.
    if let Store::Field {
      table,
      key: Operand::Register(key),
      value: Operand::Register(value),
    } = store
    {
      if table < value
        && key == value + 1
        && self.store_pc > self.start
        && matches!(lift.ins(self.store_pc-1), Some((Op::LoadK, dest, _, _, index)) if dest == key && index >= 256)
      {
        return Some(value);
      }
    }
    if let Some(source) = self.call_before_receiver(lift, store) {
      return Some(source);
    }
    let (base, preceding) = references_before_store(lift, store, self.store_pc)?;
    // A table's rounded hash capacity can outlast its final field.
    // A record prepared before the target name is evidence of a
    // separate binding even when the parent still has space.
    if matches!(store, Store::Field { .. }) && self.record_before_target(lift, base, preceding) {
      return Some(base);
    }
    // An enclosing constructor's key can be interned before this field
    // even though its first instruction reference appears in the value.
    let separate_target = match store {
      Store::Field { table, .. } => match remaining_record_fields(body, table) {
        Some(0) => true,
        Some(_) => return None,
        None => table < usize::from(lift.f.signature.parameters) || reads_bound_table(body, table),
      },
      _ => true,
    };

    // A short-circuit value can reach the store through a jump from an
    // earlier operand. Check the entire value span for references and entries.
    if let Some(first) = self.value_start {
      if matches!(body.last(), Some(Stmt::Set(to, from))
        if matches!((to.as_slice(), from.as_slice()),
          ([Expr::Reg(dst)], [Expr::Binary("and" | "or", ..)]) if *dst == base))
        && preceding
          .iter()
          .any(|at| (first..self.store_pc).contains(at))
        && !lift.has_external_entry(first, self.store_pc + 1)
      {
        return Some(base);
      }
    }

    self.ordered_operand(lift, base, preceding, separate_target)
  }
}

impl AnalyzeStoredValueOrder {
  fn ordered_operand(
    &self,
    lift: &Lift<'_>,
    base: usize,
    preceding: &[usize],
    separate_target: bool,
  ) -> Option<usize> {
    // Walk back over the value's dependencies for a straight-line producer.
    let mut needed = slot(base);
    for at in (self.start..self.store_pc).rev() {
      let instruction = lift.graph.lift(at).ok()?;
      // SETLIST and SETTABLE also update nested constructors in place.
      // Follow a field only when its table contributes to the stored value.
      let fills_table = match instruction.operation {
        Operation::List(batch) => Some(batch.table),
        Operation::Store(Store::Field { table, .. }) => Some(table),
        _ => None,
      }
      .filter(|&table| separate_target && needed.contains(table));
      if fills_table.is_none() {
        instruction.value_destination()?;
      }
      let InstructionFlow {
        reads,
        successors: [Some((next, writes)), None],
      } = lift.graph.at(at)?.flow
      else {
        return None;
      };
      if next != at + 1 {
        return None;
      }
      let writes = match (lift.graph.open_result(at), lift.graph.open_input(next)) {
        (Some(producer), Some(consumer)) if producer > consumer => range(producer, 256),
        _ => fills_table.map_or(writes, slot),
      };
      if needed & writes == Registers::EMPTY {
        return None;
      }
      if preceding.contains(&at) {
        return (!lift.has_external_entry(at, self.store_pc + 1)).then_some(base);
      }
      needed = ((needed & !writes) | reads) & !Registers::below(base);
    }
    None
  }
}

// An empty branch and a test inside a discarded operand can have the
// same edges. A target known to precede that test distinguishes them.
impl Lift<'_> {
  pub(in crate::ir) fn target_precedes_test(
    &self,
    prefix: &[Stmt],
    setup: &Range<usize>,
    store: Store,
    pc: usize,
    changed: Registers,
  ) -> Option<()> {
    let (key, receiver) = match store {
      Store::Global { name, .. } => (name, None),
      Store::Field { table, key, .. } => (key.constant()?, Some(table)),
      Store::UpvalueField { key, .. } => (key.constant()?, None),
      Store::Upvalue { .. } => return None,
    };
    let references = self.first_constant_references();
    let reference = *references.get(key)?;
    // Lua interns the destination before it parses the RHS. A higher
    // constant index introduced by the test is conclusive evidence.
    let tested = setup.start..setup.end + 1;
    let named_first =
      reference > setup.end && references[key + 1..].iter().any(|pc| tested.contains(pc));
    if !named_first {
      // The field name may already be in use. An unobserved receiver
      // prepared before the test is also evidence when its register
      // reaches the store unchanged.
      let table = receiver?;
      if (changed | self.captured_at(pc)).contains(table) {
        return None;
      }
      // A previous field's value may itself have branched. In this
      // case NEWTABLE precedes the linear setup of the current test.
      if matches!(prefix.last(), Some(Stmt::Set(to, _)) if matches!(to.as_slice(),
        [Expr::Field(receiver, _)] if matches!(receiver.as_ref(), Expr::Reg(slot) if *slot == table)))
        && remaining_record_fields(prefix, table).is_some_and(|count| count > 0)
      {
        return Some(());
      }
      let producer = setup.clone().rev().find(|&at| {
        self
          .graph
          .at(at)
          .is_some_and(|instruction| instruction.possible_writes().contains(table))
      })?;
      if self.graph.value_destination(producer) != Some(table) {
        return None;
      }
      // A constructor keeps its table alive for later record and list
      // fields. Its original capacity can establish this receiver too.
      if self.live_at(self.graph.at(pc)?.end).contains(table)
        && !matches!(self.graph.lift(producer).ok()?.operation, Operation::NewTable { record_capacity, .. } if record_capacity > 0)
      {
        return None;
      }
      if reference > setup.end
        && references[..key]
          .iter()
          .any(|at| (producer + 1..=setup.end).contains(at))
      {
        return None;
      }
    }
    Some(())
  }
}
