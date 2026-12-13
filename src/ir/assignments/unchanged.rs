//! Identify the last operand when assigning a local to itself emitted no copy.

use super::order::{ordered_store_source, target_precedes_operand};
use crate::bytecode::{Operation, RegisterValue, Store};
use crate::func::{Constant, LuaVersion};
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
    let mut eligible = Registers::below(base) & !self.hidden_slots;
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
    if lift.optimization != OptimizationLevel::Roundtrip
      || self.first_temporary < lift.f.argument_slots()
      || self.first_temporary == 0
    {
      return None;
    }
    let first = self.end.checked_sub(count)?;
    let Operation::Store(store) = lift.graph.at(first)?.operation else {
      return None;
    };
    if let Store::Field { table, .. } = store {
      // Outer keys can fill the RK range before any instruction uses
      // them. Let the constructor keep its outstanding record stores.
      if remaining_record_fields(&body[..body.len().checked_sub(count)?], table)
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
      // Later reuse above the copy identifies an independent local.
      return (!self.reused || self.first_temporary <= saved).then_some(target);
    }
    self.verify_direct_operand(lift, first, store)?;
    Some(target)
  }
}

impl AnalyzeStagedTail {
  fn verify_direct_operand(&self, lift: &Lift<'_>, first: usize, store: Store) -> Option<()> {
    let top = lift.staged_at(first)?.source;
    // A normalized Lua 5.2 global is an indexed write through _ENV.
    let indexed = match store {
      Store::Field { .. } | Store::UpvalueField { .. } => true,
      Store::Global { .. } => lift.f.version() == LuaVersion::Lua52,
      Store::Upvalue { .. } => false,
    };
    if first == 0 {
      // Lua 5.1 can omit the initial clear of a fresh nil slot.
      return (lift.f.version() == LuaVersion::Lua51 && indexed && top == lift.f.argument_slots())
        .then_some(());
    }
    let producer = lift.graph.at(first - 1)?;
    if !producer.fallthrough_writes()?.contains(top) {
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
          && index < 256
          && (lift.f.version() == LuaVersion::Lua52
            || matches!(lift.f.constants.get(index), Some(Constant::String(_)))
            || lift.first_references().rk_full >= self.end
            || index == 255 && lift.first_references().rk_full == first - 1)
      }
      Operation::Load {
        value: RegisterValue::Boolean(_),
        ..
      }
      | Operation::Clear { .. } => {
        // Lua only interns these literals for an indexed write while
        // another entry would still fit in the RK operand.
        indexed && lift.first_references().rk_full >= self.end
      }
      _ => false,
    };
    // A jump past the load makes the slot a join of distinct values.
    (direct && !lift.has_external_entry(first - 1, first + 1)).then_some(())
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
