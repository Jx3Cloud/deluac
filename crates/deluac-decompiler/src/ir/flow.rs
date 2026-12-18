//! Register capture, liveness, and allocation along normalized control-flow edges.
mod captures;
mod test_reservations;
use super::Lift;
use crate::bytecode::{fields, Exit, InstructionFlow, Op, Operation};
use crate::pass::Analyze;
use crate::registers::{range, slot, Registers};
pub(super) use captures::CaptureFlow;
use std::collections::{BTreeMap, BTreeSet};
pub(super) use test_reservations::{AnalyzeTestReservations, TestReservations};

// CLOSE reads an open upvalue, not necessarily the current value of
// that register on every path into the instruction. Keep those reads
// separate so an incoming edge can supply its own set of open slots.
pub(super) struct RegisterLiveness {
  values: Vec<Registers>,
  closes: Vec<Registers>,
}

impl RegisterLiveness {
  pub fn at(&self, pc: usize) -> Registers {
    self.on_entry(pc, Registers::ALL)
  }

  fn on_entry(&self, pc: usize, open: Registers) -> Registers {
    let values = self.values.get(pc).copied().unwrap_or(Registers::ALL);
    values | (self.closes.get(pc).copied().unwrap_or_default() & open)
  }
}

struct AnalyzeRegisterLiveness;

impl Lift<'_> {
  // Lua may forward a break past the JMP following a for loop. Both paths
  // leave the iterator at the same place without executing any Lua code.
  pub(super) fn exit_targets(&self, exit: usize) -> Vec<usize> {
    let mut targets = vec![exit];
    let mut pc = exit;
    while self.ins(pc).is_some_and(|i| i.0 == Op::Jmp) {
      let Some(next) = self.target(pc) else { break };
      if targets.contains(&next) || targets.len() >= 16 {
        break;
      }
      targets.push(next);
      pc = next;
    }
    targets
  }

  // The lowest pending PC can only reach later instructions in a forward
  // region. Once a single PC remains, both arms meet there or have exited.
  pub(super) fn forward_join(
    &self,
    fall: usize,
    jump: usize,
    end: usize,
    loop_exit: Option<usize>,
    local_target: impl Fn(usize) -> usize,
  ) -> Option<usize> {
    let mut pending = BTreeSet::from([fall, jump]);
    for _ in 0..256 {
      let pc = pending.pop_first()?;
      if pending.is_empty() {
        return Some(pc);
      }
      if let Some(&latch) = self.loop_headers().get(&pc) {
        if latch < end && self.unconditional_back_edge(latch) == Some(pc) {
          pending.insert(latch + 1);
          continue;
        }
      }
      if let Some(continuation) = self.iterator_continuation(pc) {
        if continuation > end {
          return None;
        }
        if Some(continuation) != loop_exit {
          pending.insert(continuation);
        }
        continue;
      }
      let (op, _, _, c, _) = self.ins(pc)?;
      let next = match op {
        Op::LoadBool if c != 0 => pc + 2,
        Op::Jmp => local_target(self.target(pc)?),
        Op::Eq | Op::Lt | Op::Le | Op::Test | Op::TestSet => {
          if self.ins(pc + 1)?.0 != Op::Jmp {
            return None;
          }
          let target = local_target(self.target(pc + 1)?);
          if Some(target) != loop_exit {
            if target <= pc || target > end {
              return None;
            }
            pending.insert(target);
          }
          pc + 2
        }
        Op::TailCall | Op::Return => continue, // A returning path cannot reach the continuation.
        Op::ForLoop | Op::ForPrep | Op::TForLoop => return None,
        // Count straight-line runs as one step, skipping instruction
        // payloads. Stop at a pending path even in the middle of a run.
        _ => {
          let instruction = self.graph.lift(pc).ok()?;
          if instruction.exit != Exit::Next {
            return None;
          }
          self.next_control()[instruction.end].min(*pending.first()?)
        }
      };
      if Some(next) == loop_exit {
        continue;
      }
      if next <= pc || next > end {
        return None;
      }
      pending.insert(next);
    }
    None
  }

  pub(super) fn next_control(&self) -> &[usize] {
    self.next_control.get_or_init(|| {
      let end = self.f.code.len();
      let mut next = vec![end; end + 1];
      for pc in (0..end).rev() {
        // Only real instruction starts have a successor. A payload
        // word may contain any low bits, including a branch opcode.
        next[pc] = match self.graph.lift(pc) {
          Ok(instruction) if instruction.exit == Exit::Next => next[instruction.end],
          _ => pc,
        };
      }
      next
    })
  }

  pub(super) fn loop_headers(&self) -> &BTreeMap<usize, usize> {
    self.loop_headers.get_or_init(|| {
      self
        .graph
        .iter()
        .filter_map(|(pc, instruction)| {
          if !matches!(self.f.code[pc].op, Op::Jmp | Op::ForLoop | Op::ForPrep) {
            return None;
          }
          let (head, _) = instruction.flow.successors[0]?;
          (head <= pc).then_some((head, pc))
        })
        .collect()
    })
  }
  // Folding across a back-edge target would move a one-time guard into
  // the repeated condition, or remove the entry point of the loop.
  pub(super) fn crosses_loop_header(&self, start: usize, end: usize) -> bool {
    self
      .loop_headers()
      .range(..end)
      .next_back()
      .is_some_and(|(&head, _)| head > start)
  }

  pub(super) fn cuts_loop(&self, start: usize, end: usize) -> bool {
    self
      .loop_headers()
      .range(start + 1..end)
      .any(|(_, &latch)| latch >= end)
  }

  // A folded instruction span must still have a single entry.
  pub(super) fn enters_span_after_start(&self, start: usize, end: usize) -> bool {
    (0..self.f.code.len()).any(|pc| {
      self.instruction_flow(pc).is_some_and(|flow| {
        flow
          .successors
          .into_iter()
          .flatten()
          .any(|(next, _)| next != pc + 1 && (start + 1..=end).contains(&next))
      })
    })
  }

  pub(super) fn has_external_entry(&self, start: usize, end: usize) -> bool {
    self.has_edge((0..start).chain(end..self.f.code.len()), start + 1..end)
  }

  pub(super) fn has_edge(
    &self,
    mut from: impl Iterator<Item = usize>,
    to: std::ops::Range<usize>,
  ) -> bool {
    from.any(|pc| {
      self.instruction_flow(pc).is_some_and(|flow| {
        flow
          .successors
          .into_iter()
          .flatten()
          .any(|(next, _)| to.contains(&next))
      })
    })
  }

  pub(super) fn unconditional_back_edge(&self, pc: usize) -> Option<usize> {
    if self.ins(pc)?.0 != Op::Jmp
      || pc
        .checked_sub(1)
        .and_then(|prev| self.ins(prev))
        .is_some_and(|i| {
          matches!(
            i.0,
            Op::Eq | Op::Lt | Op::Le | Op::Test | Op::TestSet | Op::TForLoop
          )
        })
    {
      return None;
    }
    self.target(pc).filter(|&head| head <= pc)
  }

  // Prove each scratch slot is overwritten or the function returns before a
  // read. Open captures can observe changes outside the instruction stream.
  pub(super) fn dead_on_edges(&self, test: usize, slots: Registers) -> bool {
    slots == Registers::EMPTY || self.dead_test_inputs(test, slots) == slots
  }

  pub(super) fn dead_test_inputs(&self, test: usize, inputs: Registers) -> Registers {
    let Some(dest) = self.target(test + 1) else {
      return Registers::EMPTY;
    };
    let open = self.captured_at(test);
    // A test and the path that creates a closure can share one CLOSE.
    // On the test edge only existing captures can observe the slot.
    let incoming = self.live_on_entry(dest, open);
    inputs & !(open | self.live_at(test + 2) | incoming)
  }

  pub(super) fn dead_from(&self, edges: Vec<(usize, Registers)>) -> bool {
    edges
      .into_iter()
      .all(|(pc, slots)| self.live_subset(pc, slots) == Registers::EMPTY)
  }

  pub(super) fn live_at(&self, pc: usize) -> Registers {
    self.register_liveness().at(pc)
  }

  pub(super) fn live_on_entry(&self, next: usize, open: Registers) -> Registers {
    if matches!(self.ins(next), Some((Op::Close, ..))) {
      self.register_liveness().on_entry(next, open)
    } else {
      self.live_at(next)
    }
  }

  pub(super) fn live_after_close(&self, pc: usize, next: usize, base: usize) -> Registers {
    let open = self.captured_at(pc) & Registers::below(base);
    self.register_liveness().on_entry(next, open)
  }

  pub(super) fn live_subset(&self, pc: usize, slots: Registers) -> Registers {
    if slots == Registers::EMPTY {
      return Registers::EMPTY;
    }
    self.live_at(pc) & slots
  }

  // Lua can prepare operands above an active local, then patch the
  // expression's destination to that local when it emits the assignment.
  pub(super) fn write_inputs_above(&self, pc: usize, dest: usize) -> Registers {
    if !matches!(self.ins(pc), Some((op, slot, ..)) if slot == dest && (matches!(op, Op::Move | Op::GetTable) || op.is_operator()))
    {
      return Registers::EMPTY;
    }
    self.instruction_flow(pc).map_or(Registers::EMPTY, |flow| {
      flow.reads & !Registers::below(dest + 1)
    })
  }

  pub(super) fn private_frame_start(
    &self,
    start: usize,
    exit: usize,
    base: usize,
    first_reference: Option<usize>,
  ) -> Option<usize> {
    let frame = !Registers::below(base);
    if (self.live_at(exit) | self.captured_at(exit)) & frame != Registers::EMPTY {
      return None;
    }
    let mut first = start;
    let mut before_reference = start;
    let mut pc = start;
    while pc < exit {
      let flow = self.instruction_flow(pc)?;
      let instruction = self.ins(pc)?;
      if first_reference.is_some_and(|at| pc <= at) && self.live_at(pc) & frame == Registers::EMPTY
      {
        before_reference = pc;
      }
      let next = pc
        + match instruction {
          (Op::SetList, _, _, 0, _) => 2,
          (Op::Closure, _, _, _, child) => {
            1 + usize::from(self.f.children[child].signature.upvalues)
          }
          _ => 1,
        };
      // A lower write finishes work in the enclosing frame. A void call
      // uses its temporaries too. A copy out of the temporary frame
      // assigns to an existing lower local, so it can stay in the arm.
      let assigns_existing =
        matches!(instruction, (Op::Move, dst, src, ..) if dst < base && src >= base);
      if !assigns_existing
        && (flow
          .successors
          .into_iter()
          .flatten()
          .any(|(_, writes)| writes & !frame != Registers::EMPTY)
          || matches!(instruction, (Op::Call | Op::Close, slot, ..) if slot < base))
      {
        first = next;
      }
      pc = next;
    }
    // Keep one-time work before the enclosing loop's entry outside the arm.
    if let Some((&head, _)) = self
      .loop_headers()
      .range(start..exit)
      .rev()
      .find(|(_, latch)| **latch >= exit)
    {
      first = first.max(head);
    }
    let fits = |first| {
      // A NEWTABLE below the private frame can still be consuming
      // operands from it. Never put its first field inside a separate
      // constant arm, even if the next arm allocates at the same base.
      let starts_in_table = first > start
        && matches!(self.ins(first - 1), Some((Op::NewTable, _, list, records, _)) if list != 0 || records != 0);
      first < exit
        && !starts_in_table
        && self.live_at(first) & frame == Registers::EMPTY
        && !self.has_external_entry(first, exit + 1)
        && !self.cuts_loop(first, exit)
        && (first == start || !self.cuts_loop(start, first))
    };
    if before_reference > first && fits(before_reference) {
      first = before_reference;
    }
    (pc == exit && fits(first)).then_some(first)
  }

  // A discarded local can occupy the slot immediately before a new
  // expression needs it as scratch space. Lua allocates these operands
  // above the active locals, so keeping the old declaration in scope
  // would move the expression's registers.
  pub(super) fn releases_literal_slot(&self, pc: usize, end: usize, register: usize) -> bool {
    let incoming = self.f.incoming_registers();
    let first_at_entry = pc == 0 && register == incoming;
    let follows_call = pc
      .checked_sub(1)
      .and_then(|prior| self.ins(prior))
      .is_some_and(|(op, base, _, results, _)| op == Op::Call && results == 1 && base <= register);
    let needs_iterator = !first_at_entry && !follows_call;
    if needs_iterator
      && !pc.checked_sub(1).is_some_and(
        |prior| matches!(self.ins(prior), Some((Op::LoadK, local, ..)) if local + 1 == register),
      )
    {
      return false;
    }
    let start = pc + 1;
    let Some((first, base, ..)) = self.ins(start) else {
      return false;
    };
    if start >= end || base != register || !(first.is_plain_lookup() || first == Op::NewTable) {
      return false;
    }
    let slot = slot(register);
    if self.captured_at(pc) & slot != Registers::EMPTY
      || self.live_at(start) & slot != Registers::EMPTY
    {
      return false;
    }
    if first == Op::NewTable {
      return !needs_iterator && !self.has_external_entry(pc, start + 1);
    }
    for at in start + 1..end.min(start + 32) {
      let Some(flow) = self.instruction_flow(at) else {
        return false;
      };
      let (op, dest, ..) = fields(self.f.code[at]);
      let [Some((next, writes)), other] = flow.successors else {
        return false;
      };
      if flow.reads & slot != Registers::EMPTY
        && (writes & slot != Registers::EMPTY || op == Op::Call && dest == register || op.is_test())
      {
        // A call followed by its generic loop step reserves the three
        // iterator slots. The discarded literal occupied the first one.
        let iterator = matches!(self.ins(at), Some((Op::Call, base, _, 4, _)) if base == register)
          && self.plain_jump_target(at + 1).is_some_and(
            |step| matches!(self.ins(step), Some((Op::TForLoop, base, ..)) if base == register),
          );
        return (!needs_iterator || iterator) && !self.has_external_entry(pc, at + 1);
      }
      if writes & slot != Registers::EMPTY || next != at + 1 || other.is_some() {
        return false;
      }
    }
    false
  }

  pub(super) fn guard_reserves_literal_slot(&self, pc: usize, end: usize, register: usize) -> bool {
    let start = pc + 1;
    let temporary = register + 1;
    if !matches!(self.ins(start), Some((op, base, ..)) if op.is_plain_lookup() && base == temporary)
    {
      return false;
    }
    let Some(test) = self.next_guard_test(start, end) else {
      return false;
    };
    let Some(join) = self
      .target(test + 1)
      .filter(|&target| target >= test + 2 && target < end)
    else {
      return false;
    };
    if !matches!(self.ins(join), Some((op, base, ..)) if op.is_plain_lookup() && base == temporary)
    {
      return false;
    }
    let reassigns_local = (join..end.min(join + 32))
      .take_while(|&at| self.graph.value_destination(at).is_some())
      .any(|at| {
        self.instruction_flow(at).is_some_and(|flow| {
          matches!(flow.successors, [Some((_, written)), None] if written.contains(register))
        })
      });
    reassigns_local
      && self
        .instruction_flow(test)
        .is_some_and(|flow| flow.reads.contains(temporary))
      && !self.live_at(start).contains(register)
      && !self.has_external_entry(pc, test + 1)
  }

  pub(super) fn lower_guard_reserves_slot(&self, pc: usize, end: usize, register: usize) -> bool {
    let test = pc + 1;
    let fall = test + 2;
    if !self.ins(test).is_some_and(|(op, ..)| op.is_plain_test())
      || !matches!(self.ins(test + 1), Some((Op::Jmp, ..)))
      || (self.captured_at(pc) | self.live_at(test)).contains(register)
    {
      return false;
    }
    let Some(join) = self
      .target(test + 1)
      .filter(|&join| (fall + 1..end).contains(&join))
    else {
      return false;
    };
    // A direct test and its assignments can use only pre-existing locals.
    // The first allocation at the join then shows the reserved slot.
    let lower = Registers::below(register);
    self.graph.value_destination(join) == Some(register + 1)
      && self
        .instruction_flow(test)
        .is_some_and(|flow| flow.reads & !lower == Registers::EMPTY)
      && (fall..join).all(|at| {
        self.instruction_flow(at).is_some_and(|flow| {
          flow.reads & !lower == Registers::EMPTY
            && matches!(flow.successors, [Some((next, writes)), None]
              if next == at + 1 && writes & !lower == Registers::EMPTY)
        })
      })
      && !self.has_external_entry(pc, join)
  }

  pub(super) fn iteration_reserves_nil(
    &self,
    start: usize,
    latch: usize,
    bindings: Registers,
  ) -> Option<Registers> {
    let (Op::LoadNil, first, last, ..) = self.ins(start)? else {
      return None;
    };
    let first_local = (0..256).rfind(|&register| bindings.contains(register))? + 1;
    let reserved = range(first, last + 1);
    // The next temporary starts immediately above these explicit nil
    // slots. Nothing else in the iteration reads or reuses the slots.
    (first == first_local
      && reserved != Registers::EMPTY
      && self.ins(start + 1).is_some_and(|(op, base, ..)| {
        base == last + 1
          && (op.is_plain_lookup() || matches!(op, Op::LoadK | Op::LoadBool | Op::NewTable))
      })
      && self.captured_at(start) & reserved == Registers::EMPTY
      && self.live_at(latch) & reserved == Registers::EMPTY
      && (start + 1..latch).all(|pc| {
        self.instruction_flow(pc).is_some_and(|flow| {
          flow.reads & reserved == Registers::EMPTY
            && flow
              .successors
              .iter()
              .flatten()
              .all(|(_, writes)| *writes & reserved == Registers::EMPTY)
        })
      })
      && !self.has_external_entry(start, latch))
    .then_some(reserved)
  }

  pub(super) fn call_reassigns_nil_group(
    &self,
    pc: usize,
    end: usize,
    first: usize,
    last: usize,
  ) -> bool {
    let base = last + 1;
    let start = pc + 1;
    if !matches!(self.ins(start), Some((op, dst, ..)) if op.is_plain_lookup() && dst == base) {
      return false;
    }
    for call in start..end {
      if let Some((Op::Call, dest, _, result_count, _)) = self.ins(call) {
        let count = result_count.saturating_sub(1);
        if dest == base && count > 0 && call + 1 + count <= end {
          // An assignment can also update older locals and can leave some
          // of the newly declared locals nil for later statements.
          let mut group_written = false;
          let copies = (0..count).all(|index| match self.ins(call + 1 + index) {
            Some((Op::Move, dst, src, ..)) if dst < base && src == base + count - 1 - index => {
              group_written |= dst >= first;
              true
            }
            _ => false,
          });
          // A repeat loop can re-enter at the call setup with these locals
          // still in scope. Entries into the middle of the assignment do
          // not provide the same evidence for a complete result copy.
          if copies && group_written && !self.has_external_entry(start, call + 1 + count) {
            return true;
          }
        }
      }
      if self
        .graph
        .value_destination(call)
        .is_none_or(|slot| slot < base)
      {
        break;
      }
    }
    false
  }

  pub(super) fn closures_reserve_nil_group(
    &self,
    pc: usize,
    end: usize,
    first: usize,
    last: usize,
  ) -> bool {
    let base = last + 1;
    let next_closure = |pc, expected| match self.ins(pc)? {
      (Op::Closure, dst, _, _, child) if dst == expected => {
        Some(pc + 1 + usize::from(self.f.children.get(child)?.signature.upvalues))
      }
      _ => None,
    };
    // Consecutive closure allocations reserve the frame above these
    // declarations. A short-circuit local initializer can occupy the
    // first slot in that frame before the closures.
    let guarded = pc + 5;
    let guarded_initializer = guarded < end
      && matches!(self.ins(pc + 1), Some((Op::GetUpval | Op::GetGlobal, dst, ..)) if dst == base)
      && matches!(self.ins(pc + 2), Some((Op::Test, dst, _, 1, _)) if dst == base)
      && matches!(self.ins(pc + 3), Some((Op::Jmp, ..)))
      && self.target(pc + 3) == Some(guarded)
      && matches!(self.ins(pc + 4), Some((Op::GetUpval | Op::GetGlobal, dst, ..)) if dst == base);
    let (start, first_closure) = if guarded_initializer {
      (guarded, base + 1)
    } else {
      (pc + 1, base)
    };
    let after =
      next_closure(start, first_closure).and_then(|next| next_closure(next, first_closure + 1));
    let slots = range(first, base);
    after.is_some_and(|after| {
      after <= end
        && self.captured_at(pc) & slots == Registers::EMPTY
        && (guarded_initializer
          || self.nil_captures_precede_value_reads(start, end, self.live_at(pc + 1) & slots))
        && !self.has_external_entry(pc, after)
    })
  }

  fn nil_captures_precede_value_reads(
    &self,
    start: usize,
    end: usize,
    mut pending: Registers,
  ) -> bool {
    if pending == Registers::EMPTY {
      return true;
    }
    // A closure binds a local slot, while an ordinary read could consume
    // a nil operand. Track the initial values until their first captures.
    for step in self.graph.lift_block(start..end) {
      let Ok(step) = step else {
        return false;
      };
      if step.exit != Exit::Next || matches!(step.operation, Operation::Close(_)) {
        return false;
      }
      let Some(flow) = self.instruction_flow(step.pc) else {
        return false;
      };
      let reads = flow.reads & pending;
      if matches!(step.operation, Operation::Closure { .. }) {
        pending &= !reads;
        if pending == Registers::EMPTY {
          return true;
        }
      } else if reads != Registers::EMPTY {
        return false;
      }
      if flow
        .successors
        .iter()
        .flatten()
        .any(|(_, writes)| *writes & pending != Registers::EMPTY)
      {
        return false;
      }
    }
    false
  }

  pub(super) fn calls_reserve_literal_slot(&self, pc: usize, end: usize, register: usize) -> bool {
    let start = pc + 1;
    let base = register + 1;
    if !matches!(self.ins(start), Some((op, dst, ..)) if op.is_plain_lookup() && dst == base)
      || self.captured_at(pc).contains(register)
      || self.live_at(start).contains(register)
    {
      return false;
    }
    // Two statements allocate their operand frames above the unread local.
    // The first call can discard its results or copy one to an older local.
    let following = (start..end)
      .take_while(|&at| {
        self.graph.value_destination(at).is_some_and(|slot| slot >= base)
          || matches!(self.ins(at), Some((Op::Call, dst, _, 1, _)) if dst == base)
      })
      .find(|&at| matches!(self.ins(at), Some((Op::Call, dst, _, 1 | 2, _)) if dst == base))
      .and_then(|call| match self.ins(call)? {
        (Op::Call, _, _, 1, _) => Some(call + 1),
        (Op::Call, _, _, 2, _)
          if matches!(self.ins(call + 1), Some((Op::Move, dst, src, ..)) if dst < register && src == base) =>
        {
          Some(call + 2)
        }
        _ => None,
      });
    following.is_some_and(|following| {
      following < end
        && (self.assignment_reuse_base(following, end, false) == Some(base)
          || self.prepared_assignment_base(following, end) == Some(base))
        && !self.has_external_entry(pc, following)
    })
  }

  pub(super) fn literal_after_call_copy(&self, pc: usize, register: usize) -> bool {
    let Some(call) = pc.checked_sub(2) else {
      return false;
    };
    // The call's result is copied back below the literal's register. The
    // literal is a separate local write, even if its value is never read.
    let base = register + 1;
    matches!(self.ins(call), Some((Op::Call, callee, _, 2, _)) if callee == base)
      && matches!(self.ins(call + 1), Some((Op::Move, dst, src, ..)) if src == base && dst < register)
      && !self.live_at(pc + 1).contains(register)
      && !self.captured_at(pc).contains(register)
      && !self.has_external_entry(call, pc + 1)
  }

  pub(super) fn literal_before_result_copy(&self, pc: usize, end: usize, register: usize) -> bool {
    let Some(producer) = pc.checked_sub(1) else {
      return false;
    };
    // A parallel assignment can write its final value directly before
    // copying an earlier result from its temporary into another local.
    let base = register + 1;
    pc + 1 < end
      && matches!(self.ins(producer), Some((op, target, _, results, _))
        if target == base && (op.is_operator() || op == Op::Call && results == 2))
      && matches!(self.ins(pc + 1), Some((Op::Move, dst, src, ..)) if src == base && dst < register)
      && !self.has_external_entry(producer, pc + 2)
  }

  pub(super) fn literal_before_copy_and_guard(
    &self,
    pc: usize,
    end: usize,
    register: usize,
  ) -> bool {
    let base = register + 2;
    let test = pc + 3;
    // The copy and scalar can reserve two slots below the field test
    // even when neither value is read on the test's outgoing edges.
    test + 1 < end
      && matches!(self.ins(pc + 1), Some((Op::Move, dst, source, ..))
        if dst == register + 1 && source < register)
      && matches!(self.ins(pc + 2), Some((Op::GetTable, dst, receiver, key, _))
        if dst == base && receiver < register && key >= 256)
      && matches!(self.ins(test), Some((Op::Eq | Op::Lt | Op::Le, _, left, right, _))
        if left == base && right >= 256 || right == base && left >= 256)
      && self.plain_jump_target(test + 1).is_some()
      && self.dead_on_edges(test, range(register, base))
      && !self.has_external_entry(pc, test + 2)
  }

  pub(super) fn arithmetic_reassigns_below_literal(
    &self,
    pc: usize,
    end: usize,
    register: usize,
  ) -> bool {
    let start = pc + 1;
    let base = register + 1;
    // Each expression prepares operands above the literal and writes
    // back into an older binding. The second write can replace the
    // literal before anything reads its initial value.
    let update = |start: usize, limit: usize| {
      if !matches!(self.ins(start), Some((Op::Move | Op::GetUpval | Op::GetGlobal | Op::GetTable, dst, ..)) if dst == base)
      {
        return None;
      }
      let store = (start..end).find(|&at| {
        self
          .graph
          .value_destination(at)
          .is_none_or(|slot| slot < base)
      })?;
      let (dst, ..) = self.graph.arithmetic(store)?;
      (dst < limit && self.write_inputs_above(store, dst).contains(base)).then_some(store + 1)
    };
    update(start, register)
      .and_then(|next| update(next, base))
      .is_some_and(|after| {
        !self.live_at(start).contains(register)
          && !self.captured_at(pc).contains(register)
          && !self.has_external_entry(start, after)
      })
  }

  pub(super) fn guarded_arithmetic_reads_initializer(
    &self,
    pc: usize,
    end: usize,
    register: usize,
  ) -> bool {
    let operand = register + 1;
    let start = pc + 1;
    if !matches!(self.ins(pc), Some((Op::LoadK, into, _, _, constant))
      if into == register && constant < 256)
      || !matches!(self.ins(start), Some((Op::GetUpval | Op::GetGlobal | Op::GetTable, into, ..)) if into == operand)
    {
      return false;
    }
    let Some(test) = self.next_guard_test(start, end) else {
      return false;
    };
    // The call and its fallback allocate above the initialized local.
    // The update then reads the old binding together with that result.
    let update = test + 3;
    update < end
      && matches!(self.ins(test - 1), Some((Op::Call, callee, _, 2, _)) if callee == operand)
      && matches!(self.ins(test), Some((Op::Test, tested, _, 1, _)) if tested == operand)
      && self.plain_jump_target(test + 1) == Some(update)
      && matches!(self.ins(test + 2), Some((Op::LoadK, into, ..)) if into == operand)
      && matches!(self.graph.arithmetic(update), Some((into, left, right))
        if into == register
          && ((left == register && right == operand) || (right == register && left == operand)))
      && !self.has_external_entry(pc, update + 1)
  }

  pub(super) fn field_store_reuses_slot_above_nil_group(
    &self,
    pc: usize,
    end: usize,
    first: usize,
    last: usize,
  ) -> bool {
    let start = pc + 1;
    let base = last + 1;
    if !matches!(self.ins(start), Some((Op::GetUpval | Op::GetGlobal | Op::GetTable, dst, ..)) if dst == base)
    {
      return false;
    }
    // The receiver is borrowed, so SETTABLE ends a statement even if the
    // value is a constructor. The next expression can reuse its slot while
    // the nil locals remain below it.
    let locals = range(first, base);
    let mut at = start;
    while at < end {
      let Some(flow) = self.instruction_flow(at) else {
        return false;
      };
      let [Some((next, writes)), None] = flow.successors else {
        return false;
      };
      let (op, dst, source, ..) = fields(self.f.code[at]);
      // A closure can capture one of the existing nil locals while the
      // field assignment uses a separate frame above the declaration.
      if next <= at
        || op != Op::Closure && flow.reads & locals != Registers::EMPTY
        || at == start && flow.reads.contains(base)
      {
        return false;
      }
      if op == Op::SetTable && dst == base {
        return next < end
          && self.f.initial_write_base(next) == Some(base)
          && self
            .instruction_flow(next)
            .is_some_and(|flow| !flow.reads.contains(base))
          && !self.has_external_entry(pc, next);
      }
      if dst < base
        || at != start && writes.contains(base) && !(op == Op::GetTable && source == base)
        || writes & Registers::below(base) != Registers::EMPTY
        || !(self.graph.value_destination(at).is_some()
          || matches!(op, Op::SetTable | Op::SetList | Op::Closure))
      {
        return false;
      }
      at = next;
    }
    false
  }

  fn register_liveness(&self) -> &RegisterLiveness {
    self
      .register_liveness
      .get_or_init(|| AnalyzeRegisterLiveness.analyze(self))
  }

  fn instruction_flow(&self, pc: usize) -> Option<InstructionFlow> {
    let mut flow = self.value_flow(pc)?;
    if let (Op::Close, base, ..) = self.ins(pc)? {
      flow.reads |= self.captured_at(pc) & range(base, 256);
    }
    Some(flow)
  }

  fn value_flow(&self, pc: usize) -> Option<InstructionFlow> {
    let step = self.graph.at(pc)?;
    let mut flow = step.flow;
    if let Operation::Closure { target, .. } = step.operation {
      // A recursive function captures the location of its destination,
      // but the new closure replaces its previous value before use.
      flow.reads &= !slot(target);
    }
    Some(flow)
  }
}

impl Analyze<&Lift<'_>> for AnalyzeRegisterLiveness {
  type Facts = RegisterLiveness;

  fn analyze(&self, lift: &Lift<'_>) -> Self::Facts {
    // A closing jump can be shared by a path that never created the
    // upvalue. Ordinary reads cross that join on both paths, but a read
    // by CLOSE only travels back through an open capture.
    let values = lift.graph.live_registers(|pc| lift.value_flow(pc));
    let closes =
      if lift.all_captures != Registers::EMPTY && lift.f.code.iter().any(|w| w.op == Op::Close) {
        lift.graph.live_registers(|pc| {
          let step = lift.graph.at(pc)?;
          let mut flow = step.flow;
          let mut open = lift.captured_at(pc);
          flow.reads = if let Operation::Close(base) = step.operation {
            let reads = open & !Registers::below(base);
            open &= Registers::below(base);
            reads
          } else {
            Registers::EMPTY
          };
          // The closure itself reads its new bindings in the ordinary
          // analysis. A recursive declaration replaces its own slot.
          for (_, writes) in flow.successors.iter_mut().flatten() {
            *writes |= !open;
          }
          Some(flow)
        })
      } else {
        Vec::new()
      };
    RegisterLiveness { values, closes }
  }
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::*;
  use crate::func::Chunk;
  use crate::source::OptimizationLevel;
  use crate::TestResult;
  use deluac_vm::mlua::Lua;

  #[test]
  fn shared_close_reads_only_the_capturing_edge() -> TestResult {
    let bytes = Lua::new()
      .load("local f; do local x = ...; if x then f = function() return x end end end; return f")
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let pc = |op| main.code.iter().position(|w| w.op == op).unwrap();
    let close = pc(Op::Close);
    let skip = pc(Op::Jmp);
    assert_eq!(lift.target(skip), Some(close));
    // RETURN reads f on both paths. Only the closure needs x, and
    // the jump skips the instruction that would have opened it.
    let f = slot(0);
    let x = slot(1);
    assert_eq!(lift.live_at(close), f | x);
    assert_eq!(lift.live_at(skip), f);
    assert_eq!(lift.live_at(pc(Op::Closure)), x);
    assert_eq!(
      lift.register_liveness().on_entry(close, Registers::EMPTY),
      f
    );
    Ok(())
  }
}
