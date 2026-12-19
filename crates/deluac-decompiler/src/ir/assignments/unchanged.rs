//! Identify the last operand when assigning a local to itself emitted no copy.

use super::order::{ordered_store_source, target_precedes_operand};
use crate::bytecode::{Arity, Operand, Operation, RegisterValue, Store, Values};
use crate::dialect::{EntryNils, RkPolicy};
use crate::func::Constant;
use crate::ir::constructors::remaining_record_fields;
use crate::ir::{Expr, Lift, Stmt};
use crate::pass::Analyze;
use crate::registers::Registers;
use crate::source::OptimizationLevel;

pub(in crate::ir) struct AnalyzeUnchangedTarget {
  pub prepared: Registers,
  pub at_entry: bool,
  pub store: usize,
  pub end: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct UnchangedTarget {
  pub register: usize,
  pub saved_address: Option<usize>,
  pub(in crate::ir) continuation: usize,
}

impl Lift<'_> {
  // The last LHS can conflict with an earlier receiver or key. In that
  // case Lua saves the old address just below the first RHS register.
  // It is the only copy that survives when the final value is unchanged.
  pub(in crate::ir) fn saved_address(
    &self,
    start: usize,
    end: usize,
    address: usize,
  ) -> Option<usize> {
    if address < self.f.argument_slots()
      || (self.live_at(end) | self.captured_at(start)).contains(address)
    {
      return None;
    }
    for pc in (0..start).rev() {
      let step = self.graph.at(pc)?;
      if step.flow.reads.contains(address) {
        return None;
      }
      if step.possible_writes() & Registers::below(address + 1) != Registers::EMPTY {
        let Operation::Load {
          destination,
          value: RegisterValue::Copy(src),
        } = step.operation
        else {
          return None;
        };
        return (destination == address && src < address && !self.has_external_entry(pc, end))
          .then_some(src);
      }
    }
    None
  }

  // If no address identifies the omitted target, choose a binding
  // below the frame, excluding pending addresses and destinations.
  fn unchanged_target(&self, start: usize, end: usize, base: usize) -> Option<UnchangedTarget> {
    let mut eligible = Registers::below(base) & !self.attempt.hidden_slots;
    let mut addresses = Registers::EMPTY;
    let mut pc = start;
    loop {
      let step = self.graph.at(pc)?;
      let store = self.staged_at(pc)?;
      addresses |= store.target_reads;
      eligible &= Registers::below(store.source) & !(store.target_reads | step.possible_writes());
      if !self.continues_assignment(pc, step.end, end) {
        let saved = store
          .source
          .checked_sub(1)
          .filter(|&r| addresses.contains(r))
          .and_then(|r| self.saved_address(start, step.end, r).map(|src| (r, src)))
          .filter(|&(_, src)| eligible.contains(src));
        return Some(UnchangedTarget {
          register: saved
            .map(|(_, src)| src)
            .or_else(|| eligible.iter().next())?,
          saved_address: saved.map(|(r, _)| r),
          continuation: step.end,
        });
      }
      pc = step.end;
    }
  }
}

// A final store can read an existing local or an encodable literal
// directly. If every path first puts it in a fresh slot, it was staged
// *before* the last operand. No store for that last operand remains.
pub(super) struct AnalyzeStagedTail {
  pub first_temporary: usize,
  pub reused: bool,
  pub end: usize,
}

impl Analyze<(&Lift<'_>, &[Stmt], usize)> for AnalyzeStagedTail {
  type Facts = Option<UnchangedTarget>;

  fn analyze(&self, (lift, body, count): (&Lift<'_>, &[Stmt], usize)) -> Self::Facts {
    if self.first_temporary < lift.f.argument_slots() || self.first_temporary == 0 {
      return None;
    }
    let first = self.end.checked_sub(count)?;
    let store = lift.graph.at(first)?.operation;
    if let Operation::Store(Store::Field { table, .. }) = store {
      // Outer keys can fill the RK range before any instruction uses
      // them. Let the constructor keep its outstanding record stores.
      if lift
        .lowering
        .get()
        .is_some_and(|schedule| schedule.may_initialize_record(first))
        || remaining_record_fields(&body[..body.len().checked_sub(count)?], table)
          .is_some_and(|remaining| remaining > 0)
      {
        return None;
      }
    }
    let target = lift.unchanged_target(first, self.end, self.first_temporary)?;
    if target.continuation != self.end {
      return None;
    }
    if let Some(saved) = target.saved_address {
      // Reuse above the copy identifies an independent local. A
      // second attempt can widen the operand window below that reuse.
      // Check the next instruction before accepting the wider window.
      if self.reused && self.first_temporary > saved
        || self.following_write(lift) == Some(saved + 1)
      {
        return None;
      }
      return Some(target);
    }
    // Reinstating the final local forces Lua to save an overlapping key
    // or receiver before the RHS can change it. Without that evidence
    // an omitted self-copy is only useful for matching bytecode.
    if lift.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    self.verify_direct_operand(lift, first, store, count)?;
    Some(target)
  }
}

impl AnalyzeStagedTail {
  // A copy or TESTSET can write the next result directly. No
  // separate call or constructor has to reclaim the operand frame.
  fn following_write(&self, lift: &Lift<'_>) -> Option<usize> {
    lift.graph.at(self.end)?.possible_writes().iter().next()
  }

  fn verify_direct_operand(
    &self,
    lift: &Lift<'_>,
    first: usize,
    store: Operation<'_>,
    count: usize,
  ) -> Option<()> {
    let top = lift.staged_at(first)?.source;
    // A normalized Lua 5.2 or 5.3 global is an indexed write through _ENV.
    let indexed = match store {
      Operation::Store(Store::Field { .. } | Store::UpvalueField { .. }) => true,
      Operation::Store(Store::Global { .. }) => lift.f.language.uses_environment_upvalue(),
      Operation::Store(Store::Upvalue { .. }) => false,
      Operation::Load {
        value: RegisterValue::Copy(_),
        ..
      } if count > 1
        && (self.reused || self.following_write(lift) == Some(self.first_temporary)) =>
      {
        false
      }
      _ => return None,
    };
    if first == 0 {
      // Lua 5.1 can omit the initial clear of a fresh nil slot.
      return (lift.f.compiler.entry_nils == EntryNils::Implicit
        && indexed
        && top == lift.f.argument_slots())
      .then_some(());
    }
    let producer = lift.graph.at(first - 1)?;
    // A jump past the load makes the slot a join of distinct values.
    if !producer.fallthrough_writes()?.contains(top)
      || lift.has_external_entry(first - 1, first + 1)
    {
      return None;
    }
    if matches!(store, Operation::Load { .. }) {
      // A scalar can target the last local directly. A separate MOVE
      // from a reused operand slot means the scalar was not last. Calls
      // and multiple results always need their own operand frame.
      return matches!(
        producer.operation,
        Operation::Load { .. }
          | Operation::Vararg(Values {
            count: Arity::Fixed(1),
            ..
          })
      )
      .then_some(());
    }
    // A choice immediately above the stored value still needs that
    // value's slot. Restoring a synthetic self-assignment would turn
    // the binding into an operand and shift both alternatives down.
    if count == 1
      && indexed
      && lift
        .graph
        .at(self.end)
        .is_some_and(|step| matches!(step.operation, Operation::Test(_)))
      && lift.plain_jump_target(self.end + 1).is_some_and(|other| {
        [self.end + 2, other].into_iter().all(|pc| {
          lift
            .graph
            .at(pc)
            .is_some_and(|step| step.possible_writes().contains(top + 1))
        })
      })
    {
      return None;
    }
    let direct = match producer.operation {
      Operation::Load {
        value: RegisterValue::Copy(src),
        ..
      } => src < self.first_temporary,
      Operation::Load {
        value: RegisterValue::Constant(index),
        ..
      } => {
        // Lua 5.1 checks available space before interning a number,
        // even if that number already has a small constant index.
        indexed
          && index < Operand::RK_LIMIT
          && (lift.f.compiler.rk != RkPolicy::CheckCapacity
            || lift
              .f
              .constants
              .get(index)
              .and_then(Constant::as_string)
              .is_some()
            || lift.first_references().rk_full >= self.end
            || index == Operand::RK_LIMIT - 1 && lift.first_references().rk_full == first - 1)
      }
      Operation::Load {
        value: RegisterValue::Boolean(value),
        ..
      } => indexed && lift.prefers_staged_literal(self.end, Some(value)),
      Operation::Clear { .. } => indexed && lift.prefers_staged_literal(self.end, None),
      _ => false,
    };
    direct.then_some(())
  }
}

impl Analyze<(&Lift<'_>, &[Stmt])> for AnalyzeUnchangedTarget {
  type Facts = Option<UnchangedTarget>;

  fn analyze(&self, (lift, prefix): (&Lift<'_>, &[Stmt])) -> Self::Facts {
    let top = lift.staged_at(self.store)?.source;
    let incoming = lift.f.argument_slots();
    let first = lift.graph.at(self.store)?;
    let implicit_nil = self.at_entry && top == incoming && !self.prepared.contains(top);
    if top < incoming
      || !(self.prepared.contains(top) || implicit_nil)
      || (lift.captured_at(self.store) | lift.live_at(first.end)).contains(top)
      || first.end < self.end
        && lift
          .staged_at(first.end)
          .is_some_and(|later| later.source > top)
    {
      return None;
    }

    // Follow the complete producer, including a method lookup or an
    // earlier choice. A name interned before the target identifies a
    // separate local and excludes the combined assignment.
    let mut producer = self.store..self.store;
    for stmt in prefix.iter().rev() {
      let Stmt::Set(targets, _) = stmt else { break };
      if !targets
        .iter()
        .all(|target| matches!(target, Expr::Reg(dst) if *dst >= top))
      {
        break;
      }
      let Some(span) = targets.range() else { break };
      if producer.end == self.store
        && targets
          .iter()
          .any(|target| matches!(target, Expr::Reg(dst) if *dst == top))
      {
        producer.end = span.end;
      }
      producer.start = span.start;
    }
    if ordered_store_source(lift, producer.start..self.store).is_some() {
      return None;
    }
    // One isolated store could just consume a local. Require separate
    // evidence that this value was staged before the discarded test.
    let target = lift.unchanged_target(self.store, self.end, top)?;
    if !implicit_nil
      && target.saved_address.is_none()
      && !lift.continues_assignment(self.store, first.end, self.end)
      && !target_precedes_operand(lift, self.store, producer)
    {
      return None;
    }

    Some(target)
  }
}
