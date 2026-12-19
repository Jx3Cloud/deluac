//! Recover assignment windows from their operand origins and register uses.
mod order;
mod unchanged;
pub(super) use unchanged::AnalyzeUnchangedTarget;
pub(crate) use unchanged::UnchangedTarget;
mod window;

pub(super) use order::{ordered_store_source, AnalyzeStoredValueOrder};
pub(crate) use window::AssignmentWindowRecovery;

use super::origins::{OperandGroup, StatementOrigins};
use super::{regs, Expr, Lift, LocalScopeEnd, OptimizationLevel, Stmt};
use crate::bytecode::{Op, Operation, RegisterValue};
use crate::dialect::EntryNils;
use crate::pass::{Analyze, Plan, Transform};
use crate::registers::{range, slot, Registers};
use std::ops::RangeInclusive;

use super::frames::{
  staged_store, AnalyzeCallContinuation, AnalyzeFrameFrontier, AnalyzeNumericIteratorFrame,
  AnalyzeStagedResult, AnalyzeStoreRun,
};
use order::AnalyzeParallelNameOrder;
use window::{AnalyzeAssignmentOperandWindow, PlanAssignmentOperandWindow};

pub(super) struct LiftNilAssignment<'lift, 'code> {
  pub lift: &'lift Lift<'code>,
  pub pc: usize,
  pub end: usize,
}

pub(super) enum NilAssignment {
  Assignment(Stmt),
  Split {
    prefix: Stmt,
    operand: Stmt,
  },
  Scoped {
    statements: [Stmt; 2],
    continuation: usize,
  },
}

impl Transform<(usize, usize)> for LiftNilAssignment<'_, '_> {
  type Output = Option<NilAssignment>;

  fn apply(&self, (first, last): (usize, usize)) -> Self::Output {
    let count = last.checked_sub(first)? + 1;
    if count > 1 && self.lift.optimization == OptimizationLevel::Roundtrip {
      if let Some((continuation, statements)) = self
        .lift
        .scoped_field_assignment(self.pc, self.end, first, last)
      {
        return Some(NilAssignment::Scoped {
          statements,
          continuation,
        });
      }
    }
    // Lua 5.2 and 5.3 emit explicit clears for entry locals. If the following
    // frame starts immediately above the cleared slots, trimming even a
    // never-read slot shifts every local and closure in that frame.
    if self.lift.f.compiler.entry_nils == EntryNils::Explicit
      && self.lift.optimization == OptimizationLevel::Roundtrip
      && self.pc == 0
      && first == self.lift.f.incoming_registers()
      && !self.lift.loop_headers().contains_key(&0)
      && self.lift.graph.lift(1).is_ok_and(|next| {
        next.value_destination() == Some(last + 1)
          || matches!(next.operation, Operation::Closure {target, ..} if target == last + 1)
      })
    {
      return Some(NilAssignment::Assignment(Stmt::assign(
        regs(first, count),
        vec![Expr::RetainedInitializer(Box::new(Expr::Nil))],
      )));
    }
    if count > 1
      && self.lift.optimization == OptimizationLevel::Roundtrip
      && (AnalyzeNilCopyBeforeIterator {
        clear: self.pc,
        end: self.end,
      })
      .analyze((self.lift, first..=last))
    {
      return Some(NilAssignment::Assignment(Stmt::assign(
        regs(first, count),
        vec![Expr::RetainedInitializer(Box::new(Expr::Nil))],
      )));
    }
    if count > 1 {
      let split = self.staged_suffix(first, last).or_else(|| {
        (self.lift.optimization == OptimizationLevel::Roundtrip
          && self.lift.nil_store_reuses_top_slot(self.pc, self.end, last))
        .then_some(last)
      });
      if let Some(base) = split {
        return Some(NilAssignment::Split {
          prefix: Stmt::assign(
            regs(first, base - first),
            vec![Expr::RetainedInitializer(Box::new(Expr::Nil))],
          ),
          operand: Stmt::assign(regs(base, last - base + 1), vec![Expr::Nil]),
        });
      }
    }
    Some(NilAssignment::Assignment(Stmt::assign(
      regs(first, count),
      vec![Expr::Nil],
    )))
  }
}

impl LiftNilAssignment<'_, '_> {
  // A single target can consume the last cleared slot after evaluating
  // extra scalar operands. Every extra value must start above that slot
  // and leave the destination and earlier local bindings untouched.
  fn single_nil_store(&self, mut pc: usize, last: usize) -> Option<usize> {
    let Self { lift, end, .. } = *self;
    let mut expected = last + 1;
    while pc < end {
      let step = lift.graph.at(pc)?;
      if step.value_destination() != Some(expected) {
        break;
      }
      if step.flow.reads & !Registers::below(last) != Registers::EMPTY {
        return None;
      }
      expected += 1;
      pc = step.end;
    }
    let store = lift.staged_at(pc)?;
    let after = lift.graph.at(pc)?.end;
    (store.source == last
      && after < end
      && !lift.captured_at(pc).contains(last)
      && !lift.live_at(after).contains(last))
    .then_some(after)
  }

  // One load can supply a single-result return. Other consumers
  // expose their operand frame through assignment_reuse_base.
  fn reused_after_store(&self, after: usize, base: usize) -> bool {
    let Self { lift, end, .. } = *self;
    if lift.assignment_reuse_base(after, end, false) == Some(base) {
      return true;
    }
    let Some(step) = lift.graph.at(after) else {
      return false;
    };
    step.end < end
      && step.value_destination() == Some(base)
      && !step.flow.reads.contains(base)
      && matches!(lift.ins(step.end), Some((Op::Return, slot, 2, ..)) if slot == base)
  }

  // The compiler can coalesce initialization of locals and staging of
  // nil operands into one clear. Split only at a proven store boundary.
  fn staged_suffix(&self, first: usize, last: usize) -> Option<usize> {
    let Self { lift, pc, end } = *self;
    let next = lift.graph.at(pc)?.end;
    let mut after = (AnalyzeStagedResult { result: last, end })
      .analyze((lift, next))
      .map(|stores| stores.end)
      .or_else(|| self.single_nil_store(next, last))?;
    let mut base = last;
    while base > first && lift.continues_assignment(after - 1, after, end) {
      base -= 1;
      after = lift.graph.at(after)?.end;
    }
    if base <= first || lift.has_external_entry(pc, after) {
      return None;
    }
    (self.reused_after_store(after, base)
      || lift.optimization == OptimizationLevel::Roundtrip
        && AnalyzeParallelNameOrder.analyze((lift, pc..after)))
    .then_some(base)
  }
}

struct AnalyzeNilCopyBeforeIterator {
  clear: usize,
  end: usize,
}

impl Analyze<(&Lift<'_>, RangeInclusive<usize>)> for AnalyzeNilCopyBeforeIterator {
  type Facts = bool;

  fn analyze(&self, (lift, slots): (&Lift<'_>, RangeInclusive<usize>)) -> bool {
    let Ok(copy) = lift.graph.lift(self.clear + 1) else {
      return false;
    };
    if !matches!(copy.operation, Operation::Load {
      destination, value: RegisterValue::Copy(source),
    } if slots.contains(&destination) && source < *slots.start())
    {
      return false;
    }
    // The iterator allocates above the whole group. Keep the declaration
    // before the copy so it still reserves the lower and higher slots.
    (AnalyzeNumericIteratorFrame { end: self.end }).analyze((lift, copy.end))
      == Some(*slots.end() + 1)
      && !lift.has_external_entry(self.clear, copy.end + 4)
  }
}

struct AssignmentFrame {
  base: usize,
  reused: bool,
}

struct AssignmentRewrite {
  group: OperandGroup,
  base: usize,
  statement: Stmt,
}

impl Lift<'_> {
  pub(super) fn recover_parallel_assignment(
    &mut self,
    pc: usize,
    next: usize,
    end: usize,
    body: &mut Vec<Stmt>,
    origins: &mut StatementOrigins,
  ) {
    if !matches!(body.last(), Some(Stmt::Set(_, values)) if matches!(values.as_slice(), [Expr::Reg(_)]))
    {
      return;
    }
    let analysis = AnalyzeAssignmentFrame {
      lift: self,
      pc,
      end,
    };
    // An assignment can mix locals, fields and upvalues. Preserve the
    // operand frame until we have accounted for all reversed stores.
    let frame = analysis.analyze(next);
    let reused_base = frame
      .as_ref()
      .filter(|frame| frame.reused)
      .map(|frame| frame.base);
    if reused_base.is_none() && self.continues_assignment(pc, next, end) {
      return;
    }
    if let Some(base) = reused_base {
      self.retain_ordered_store_operands(body, origins, base, next);
    }
    let plan = |frame| {
      PlanParallelAssignment {
        lift: self,
        frame,
        pc,
        next,
      }
      .plan((body, origins))
    };
    let rewrite = frame
      .and_then(&plan)
      .or_else(|| self.staged_length_copy(pc, end, body, origins))
      .or_else(|| {
        if self.options.assignment_windows == AssignmentWindowRecovery::Disabled {
          return None;
        }
        let window = AnalyzeAssignmentOperandWindow.analyze((&*self, pc, next))?;
        PlanAssignmentOperandWindow {
          lift: self,
          end,
          reused_base,
        }
        .plan((body, origins, window))
      });
    if let Some(rewrite) = rewrite {
      ApplyParallelAssignment.apply((self, rewrite, body, origins));
    }
  }
}

struct AnalyzeAssignmentFrame<'lift, 'code> {
  lift: &'lift Lift<'code>,
  pc: usize,
  end: usize,
}

impl Lift<'_> {
  pub(super) fn continues_assignment(&self, pc: usize, next: usize, end: usize) -> bool {
    if next >= end {
      return false;
    }
    let (Some(current), Some(later)) = (self.staged_at(pc), self.staged_at(next)) else {
      return false;
    };
    later.source + 1 == current.source
      && later.source >= self.f.argument_slots()
      && !order::starts_new_assignment(self, pc, next)
  }
}

impl Analyze<usize> for AnalyzeAssignmentFrame<'_, '_> {
  type Facts = Option<AssignmentFrame>;

  fn analyze(&self, next: usize) -> Self::Facts {
    let Self { lift, pc, end } = *self;
    let stores = AnalyzeStoreRun { end }.analyze((lift, next));
    let following = stores.next;
    let eligible = |base: &usize| stores.reads & !Registers::below(*base) == Registers::EMPTY;
    let reused = (following < end)
      .then(|| {
        // A following assignment can prepare a field operand at the same
        // base even when no statements separate the two operand windows.
        lift
          .assignment_reuse_base(following, end, false)
          .or_else(|| lift.prepared_assignment_base(following, end))
          .or_else(|| lift.field_initializer_after_assignment(following, end))
          .or_else(|| lift.guarded_assignment_reuse_base(following, end))
          .or_else(|| lift.closure_frame_base(following, end))
          // RETURN0 marks the bottom of the released frame. Only claim
          // the frame when this store consumes that slot as a value or
          // address. An earlier target can still own a staged key.
          .or_else(|| {
            let base = lift.bare_return_base(following)?;
            lift.graph.at(pc)?.flow.reads.contains(base).then_some(base)
          })
      })
      .flatten()
      .filter(eligible);
    if let Some(base) = reused {
      return Some(AssignmentFrame { base, reused: true });
    }
    let base = lift
      .terminal_assignment_base(pc, following, end)
      .or_else(|| {
        if following >= end {
          return None;
        }
        lift
          .assignment_reuse_base(following, end, true)
          .or_else(|| lift.prepared_assignment_base(following, end))
          // A closure writing below its captures updates an existing
          // local. It cannot bound the preceding assignment frame.
          .or_else(|| lift.closure_frame_base(following, end))
      })
      .or_else(|| {
        // A run of stores can finish before a statement that gives us
        // no evidence of register reuse. Try its lowest source only at
        // the end of the register stores. The plan still needs proof
        // from the original constant or upvalue order.
        let previous = lift.graph.lift(pc.checked_sub(1)?).ok()?.operation;
        let current = lift.graph.lift(pc).ok()?.operation;
        if !matches!(
          (previous, current),
          (Operation::Store(_), Operation::Store(_))
        ) {
          return None;
        }
        Some(staged_store(current)?.source)
      })
      .filter(eligible)?;
    Some(AssignmentFrame {
      base,
      reused: false,
    })
  }
}

impl Lift<'_> {
  fn field_initializer_after_assignment(&self, start: usize, end: usize) -> Option<usize> {
    let (op, base, table, key, _) = self.ins(start)?;
    let next = match op {
      Op::GetTable if table < base && (key < base || key >= 256) => start + 1,
      Op::GetTabUp if key < base || key >= 256 => start + 1,
      Op::GetUpval | Op::GetGlobal => {
        let indexed_upvalue = op == Op::GetUpval
          && matches!(self.ins(start + 1), Some((Op::GetUpval, into, ..)) if into == base + 1)
          && matches!(self.ins(start + 2), Some((Op::GetTable, into, receiver, key, _))
            if into == base + 1 && receiver == into && key >= 256);
        let indexed_global = op == Op::GetGlobal
          && matches!(self.ins(start + 1), Some((Op::GetTable, into, receiver, key, _))
            if into == base && receiver == base && key >= 256)
          && matches!(self.ins(start + 2), Some((Op::GetTable, into, receiver, key, _))
            if into == base + 1 && receiver < base && key >= 256);
        // The receiver and its computed key occupy adjacent slots.
        // The lookup initializes the local in the first slot.
        if !(indexed_upvalue || indexed_global)
          || !matches!(self.ins(start + 3), Some((Op::GetTable, into, receiver, key, _))
            if into == base && receiver == base && key == base + 1)
          || self.has_external_entry(start, start + 4)
        {
          return None;
        }
        start + 4
      }
      _ => return None,
    };
    if next >= end {
      return None;
    }
    // When the next operand frames start above this field value, the
    // lookup can open a local in the slot previously used by the assignment.
    let frontier = AnalyzeFrameFrontier {
      reserved: base,
      end,
    };
    (frontier.analyze((self, &[next])) == Some(base + 1)).then_some(base)
  }

  fn staged_length_copy(
    &self,
    pc: usize,
    end: usize,
    body: &[Stmt],
    origins: &StatementOrigins,
  ) -> Option<AssignmentRewrite> {
    if self.optimization != OptimizationLevel::Roundtrip || pc + 2 >= end {
      return None;
    }
    let (Op::Move, dst, base, ..) = self.ins(pc)? else {
      return None;
    };
    let start = pc.checked_sub(1)?;
    let following = pc + 3;
    // The lower literal updates leave the slot free for the next frame.
    // Its allocation can be just beyond the current region.
    let limit = self.f.code.len().min(following + 32);
    if dst + 2 >= base
      || !matches!(self.ins(start), Some((Op::Len, result, input, ..)) if result == base && input < base)
      || !matches!(self.ins(pc + 1), Some((Op::LoadK, local, ..)) if local == dst + 1)
      || !matches!(self.ins(pc + 2), Some((Op::LoadK, local, ..)) if local == dst + 2)
      || self.assignment_reuse_base(following, limit, false) != Some(base)
      || (self.live_at(pc + 1) | self.captured_at(pc)).contains(base)
      || self.has_external_entry(start, pc + 1)
    {
      return None;
    }
    let index = body.len().checked_sub(2)?;
    let origin = origins.operand_at(index)?;
    if origin.instruction != start {
      return None;
    }
    let [Stmt::Set(from, value), Stmt::Set(to, copy)] = &body[index..] else {
      return None;
    };
    Some(AssignmentRewrite {
      group: OperandGroup {
        origin,
        continuation: pc + 1,
      },
      base,
      statement: Stmt::Locals(
        slot(base),
        vec![
          Stmt::Set(from.clone(), value.clone()),
          Stmt::Set(to.clone(), copy.clone()),
        ],
        LocalScopeEnd::BeforeReuse,
      ),
    })
  }

  fn retain_ordered_store_operands(
    &self,
    body: &mut [Stmt],
    origins: &StatementOrigins,
    base: usize,
    next: usize,
  ) {
    let Some((start, stores)) = crate::simplify::retained_staged_stores(body, base) else {
      return;
    };
    let Some(origin) = origins.operand_at(start) else {
      return;
    };
    if self.has_external_entry(origin.instruction, next) {
      return;
    }
    for stmt in &mut body[stores..] {
      let Stmt::Set(_, values) = stmt else {
        unreachable!();
      };
      if let [Expr::Reg(source)] = values.as_mut_slice() {
        values[0] = Expr::RetainedLocal(*source);
      }
    }
  }
}

struct PlanParallelAssignment<'lift, 'code> {
  lift: &'lift Lift<'code>,
  frame: AssignmentFrame,
  pc: usize,
  next: usize,
}

impl Plan<(&[Stmt], &StatementOrigins)> for PlanParallelAssignment<'_, '_> {
  type Output = Option<AssignmentRewrite>;

  fn plan(&self, (body, origins): (&[Stmt], &StatementOrigins)) -> Self::Output {
    let Self {
      lift,
      ref frame,
      pc,
      next,
    } = *self;
    let incoming = lift.f.argument_slots();
    let at_entry = origins.starts_at_function_entry() && frame.base >= incoming;
    let tail = unchanged::AnalyzeStagedTail {
      first_temporary: frame.base,
      reused: frame.reused,
      end: next,
    };
    let assignment = crate::simplify::parallel_assignment(
      body,
      lift.f.compiler.computed_upvalue_keys,
      frame.base,
      at_entry,
      |count| tail.analyze((lift, body, count)),
      || (lift.live_at(next), lift.captured_at(pc)),
      lift.f.constant_pool(),
    )?;
    let start = assignment.start;
    let base = assignment.first_temporary;
    let mut statement = assignment.statement;
    let origin = origins.operand_at(start)?;
    let first = origin.instruction;
    if lift.has_external_entry(first, next) {
      return None;
    }
    // A key may already be interned by an enclosing branch, outside these
    // statements. Check the reconstructed assignment in that name order.
    let mut inputs = slot(base);
    let preserves_layout = match &mut statement {
      Stmt::Set(targets, values) => {
        let references = lift.first_constant_references();
        if lift.optimization == OptimizationLevel::Roundtrip {
          order::retain_choice_input(&body[..start], targets, values, references, first);
        }
        if frame.reused {
          targets.retain_address_bindings(base);
        }
        for target in targets.iter().filter(|t| matches!(t, Expr::Field(..))) {
          inputs |= target.reads();
        }
        // An unwritten entry slot consumed by a store is the initial nil
        // supplied by the VM. Emitting a literal store would lose that slot.
        let initial_nil = at_entry
          && first == 0
          && matches!(values.first(), Some(Expr::Nil))
          && lift
            .graph
            .possible_writes(first..pc)
            .is_some_and(|writes| !writes.contains(base));
        (frame.reused
          || base < frame.base
          || assignment.omitted_target
          || initial_nil
          || targets.len() > values.len()
          || AnalyzeParallelNameOrder.analyze((lift, first..next)))
          && crate::simplify::assignment_constants_in_order(
            &body[..start],
            targets,
            values,
            lift.f.constant_pool(),
            |index| references.get(index).is_some_and(|&pc| pc < first),
          )
      }
      Stmt::Locals(..) => frame.reused,
      _ => false,
    };
    preserves_layout.then_some(AssignmentRewrite {
      group: OperandGroup {
        origin,
        continuation: next,
      },
      base,
      statement: statement.with_write_origin(lift.write_origin(first..next, inputs, None)),
    })
  }
}

impl AssignmentRewrite {
  // A surplus initializer can occupy the slot where the next
  // assignment saves a table key. The copy overwrites it before
  // any callbacks. Only a roundtrip needs the discarded write.
  fn finish_initializer(&self, lift: &Lift<'_>, body: &mut [Stmt]) {
    let base = self.base;
    let pc = self.group.origin.instruction;
    let Some(previous @ Stmt::Set(..)) = body.last_mut() else {
      return;
    };
    if !matches!(&*previous, Stmt::Set(to, values)
      if to.as_slice() == [Expr::Reg(base)] && matches!(values.as_slice(), [Expr::Nil])
        && to.range().is_some_and(|range| range.end == pc)
        && to.attributes.is_empty())
      || !matches!(lift.ins(pc), Some((Op::Move, dst, src, ..)) if dst == base && src < base)
      || lift.captured_at(pc).contains(base)
    {
      return;
    }
    let clear = std::mem::replace(previous, Stmt::Empty);
    if lift.optimization == OptimizationLevel::Roundtrip {
      *previous = Stmt::Locals(slot(base), vec![clear], LocalScopeEnd::BeforeReuse);
    }
  }
}

struct ApplyParallelAssignment;

impl
  Transform<(
    &mut Lift<'_>,
    AssignmentRewrite,
    &mut Vec<Stmt>,
    &mut StatementOrigins,
  )> for ApplyParallelAssignment
{
  type Output = ();

  fn apply(
    &self,
    (lift, rewrite, body, origins): (
      &mut Lift<'_>,
      AssignmentRewrite,
      &mut Vec<Stmt>,
      &mut StatementOrigins,
    ),
  ) {
    // LOADNIL writes absorbed into assignment operands no longer reserve
    // locals for sibling regions or later iterations.
    let origin = rewrite.group.origin;
    lift
      .attempt
      .assignment_nils
      .extend(
        (origin.instruction..rewrite.group.continuation).filter(|&pc| {
          lift
            .graph
            .lift(pc)
            .is_ok_and(|ins| matches!(ins.operation, Operation::Clear { .. }))
        }),
      );
    body.truncate(origin.statement);
    rewrite.finish_initializer(lift, body);
    if lift.optimization == OptimizationLevel::Roundtrip
      && matches!(rewrite.statement, Stmt::Set(..))
    {
      // Folding the stores hides the allocation above these locals.
      // Their initializers can be dead when a later write replaces them.
      for (slot, stmt) in (0..rewrite.base).rev().zip(body.iter_mut().rev()) {
        let Stmt::Set(to, from) = stmt else { break };
        if to.as_slice() != [Expr::Reg(slot)] {
          break;
        }
        if let [value @ (Expr::K(_) | Expr::Bool(_) | Expr::Nil)] = from.as_mut_slice() {
          *value = Expr::RetainedInitializer(Box::new(std::mem::replace(value, Expr::Nil)));
        }
      }
    }
    body.push(rewrite.statement);
    origins.complete_assignment(origin.statement);
    if origin.instruction == 0 {
      lift.attempt.entry_assignment_base = Some(rewrite.base);
    }
  }
}

impl Lift<'_> {
  pub(super) fn assignment_reuse_base(
    &self,
    pc: usize,
    end: usize,
    include_field_receiver: bool,
  ) -> Option<usize> {
    let (op, base, b, c, _) = self.ins(pc)?;
    match op {
      // A read-modify-write on a captured field uses the same temporary
      // for the lookup, arithmetic, and final store. Its key stays live.
      Op::GetTabUp
        if pc + 2 < end
          && matches!(self.graph.arithmetic(pc + 1), Some((dst, src, _)) if dst == base && src == base)
          && matches!(self.ins(pc + 2), Some((Op::SetTabUp, table, key, src, _))
          if table == b && key == c && src == base) =>
      {
        Some(base)
      }
      Op::NewTable | Op::Method => Some(base),
      // LOADNIL can combine a local clear with a temporary used for
      // another target below it. The copy identifies the reused slot.
      Op::LoadNil
        if pc + 1 < end
          && matches!(self.ins(pc + 1), Some((Op::Move, dst, src, ..)) if src == b && dst < base) =>
      {
        Some(b)
      }
      Op::LoadK | Op::LoadBool | Op::LoadNil if op != Op::LoadBool || c == 0 => {
        // A following return can consume a single literal from this slot.
        matches!(self.ins(pc + 1), Some((Op::Return, returned, 2, ..)) if returned == base)
          .then_some(base)
      }
      Op::Move | Op::GetUpval | Op::GetGlobal | Op::GetTable => {
        // A load can also assign to a local directly. Look for a consumer
        // that uses the loaded slot as the base of its operand frame.
        for at in pc + 1..end {
          match self.ins(at)? {
            (Op::Call | Op::TailCall, callee, ..) if callee == base => return Some(base),
            (Op::Return, returned, count, ..) if returned == base && count > 2 => {
              return Some(base)
            }
            (Op::SetTable, receiver, ..) if receiver == base => {
              // The receiver's slot is temporary if the expression after
              // this store starts its own operand frame at the same base.
              return (include_field_receiver
                || self.prepared_value_base(at + 1, end) == Some(base))
              .then_some(base);
            }
            (Op::GetTable | Op::Method, dst, receiver, ..) if dst == base && receiver == base => {}
            (op, dst, _, skip, _)
              if dst > base
                && (op.is_plain_load()
                  || op.is_operator()
                  || matches!(op, Op::NewTable | Op::Call))
                && (op != Op::LoadBool || skip == 0) => {}
            (Op::Eq | Op::Lt | Op::Le | Op::Test | Op::TestSet | Op::Vararg, ..) => {
              return AnalyzeCallContinuation {
                start: pc,
                base,
                end,
              }
              .analyze((self, at));
            }
            (Op::SetTable, table, ..) | (Op::SetList, table, _, 1.., _) if table > base => {}
            _ => break,
          }
        }
        None
      }
      _ => None,
    }
  }
  fn guarded_assignment_reuse_base(&self, pc: usize, end: usize) -> Option<usize> {
    if let Some(test) = self.test_set_for_lift(pc) {
      let base = test.copy.destination;
      let join = self.plain_jump_target(pc + 1)?;
      // A field write or a scalar return can consume a short-circuit
      // result where the preceding assignment began staging its operands.
      return (join < end
        && join > pc + 2
        && test.copy.source < base
        && match self.ins(join)? {
          (Op::SetTable, table, key, value, _) => {
            table < base && (key < base || key >= 256) && value == base
          }
          (Op::Return, result, 2, ..) => result == base,
          _ => false,
        })
      .then_some(base);
    }
    let (op, tested, left, right, _) = self.ins(pc)?;
    if !op.is_plain_test() || self.ins(pc + 1)?.0 != Op::Jmp {
      return None;
    }
    let start = pc + 2;
    let stop = end.min(self.target(pc + 1)?);
    if start >= stop {
      return None;
    }
    // A guard over existing operands leaves the assignment's frame free
    // for the first assignment or call in its fallthrough block.
    let base = self
      .assignment_reuse_base(start, stop, false)
      .or_else(|| self.prepared_assignment_base(start, stop))
      .or_else(|| self.bare_return_base(start))
      .or_else(|| self.literal_choice_base(pc, start, stop))?;
    let existing = |operand| operand < base || operand >= 256;
    (if op == Op::Test {
      tested < base
    } else {
      existing(left) && existing(right)
    })
    .then_some(base)
  }
  pub(super) fn nil_store_reuses_top_slot(&self, pc: usize, end: usize, last: usize) -> bool {
    let following = pc + 2;
    if following >= end
      || !matches!(self.ins(pc + 1), Some((Op::SetGlobal | Op::SetUpval, source, ..)) if source == last)
      || self.captured_at(pc).contains(last)
      || self.live_at(following).contains(last)
      || self.has_external_entry(pc, following + 1)
    {
      return false;
    }
    if self.assignment_reuse_base(following, end, false) == Some(last) {
      return true;
    }
    // Consecutive scalar stores can keep using the same scratch slot
    // before an independent expression starts there.
    let mut next = following;
    while next + 1 < end && next < following + 64 {
      let Some((op, slot, rhs, skip, _)) = self.ins(next) else {
        break;
      };
      let scalar = slot == last
        && (op == Op::LoadK || op == Op::LoadBool && skip == 0 || op == Op::LoadNil && rhs == last);
      if !scalar
        || !matches!(self.ins(next + 1), Some((Op::SetGlobal | Op::SetUpval, source, ..)) if source == last)
      {
        break;
      }
      next += 2;
    }
    next > following
      && next < end
      && self.assignment_reuse_base(next, end, false) == Some(last)
      && !self.has_external_entry(pc, next + 1)
  }
  fn terminal_assignment_base(&self, pc: usize, next: usize, end: usize) -> Option<usize> {
    let base = match self.ins(pc)? {
      (Op::Move, dst, source, ..) if dst < source => source,
      (Op::SetTable | Op::SetTabUp, _, _, source, _) if source < 256 => source,
      (Op::SetGlobal | Op::SetUpval, source, ..) => source,
      _ => return None,
    };
    let existing = |operand| operand < base || operand >= 256;
    if next == end {
      return Some(base);
    }
    match self.ins(next)? {
      (Op::Return, _, 1, ..) => Some(base),
      (Op::Return, returned, 2, ..) if returned < base => Some(base),
      // An edge leaving a block may consume no temporary registers. The
      // staged source of the final store supplies a candidate in this case.
      (Op::Jmp, ..) if self.target(next)? >= end => Some(base),
      (Op::Eq | Op::Lt | Op::Le, _, left, right, _) if existing(left) && existing(right) => {
        Some(base)
      }
      (Op::Test, tested, ..) if tested < base => Some(base),
      // A final field read can assign to an older local after two
      // staged arithmetic results are stored in reverse order.
      (Op::GetTable, dst, receiver, key, _)
        if dst < base
          && receiver < base
          && existing(key)
          && next + 1 == end
          && pc >= 2
          && matches!(self.ins(pc - 1), Some((Op::SetTable, _, _, high, _)) if high == base + 1)
          && self
            .graph
            .arithmetic(pc - 2)
            .is_some_and(|(into, ..)| into == base + 1) =>
      {
        Some(base)
      }
      (Op::ForLoop | Op::TForLoop | Op::Close, ..) => Some(base),
      (Op::LoadK | Op::LoadNil, dst, ..) if dst == base => Some(base),
      _ => None,
    }
  }
  // With more values than targets Lua evaluates the entire expression
  // list in consecutive slots, then stores only the assigned prefix.
  pub(super) fn retain_discarded_assignment_values(
    &self,
    pc: usize,
    end: usize,
    body: &mut Vec<Stmt>,
    stmt: &mut Stmt,
  ) -> Option<()> {
    let Stmt::Set(to, from) = stmt else {
      return None;
    };
    let ([target @ (Expr::Global(_) | Expr::Up(_) | Expr::Field(..))], [Expr::Reg(base)]) =
      (to.as_slice(), from.as_slice())
    else {
      return None;
    };
    if let Some((start, target, values)) =
      self.discarded_call_after_constructor(pc, end, body, target, *base)
    {
      body.truncate(start);
      *stmt = Stmt::assign(vec![target], values);

      return Some(());
    }
    let (_, last, ..) = self.ins(pc.checked_sub(1)?)?;
    if last <= *base || target.reads() & !Registers::below(*base) != Registers::EMPTY {
      return None;
    }
    let count = last - *base + 1;
    let first = pc.checked_sub(count)?;
    let previous = body.len().checked_sub(count)?;
    let next = pc + 1;
    if next >= end
      || !matches!(self.ins(next),
        Some((Op::GetUpval | Op::GetGlobal | Op::GetTable | Op::NewTable | Op::Method, allocation, ..)) if allocation <= *base
      )
      || (self.live_at(next) | self.captured_at(pc)) & range(*base, last + 1) != Registers::EMPTY
    {
      return None;
    }
    let mut values = Vec::with_capacity(count);
    for (offset, producer) in body[previous..].iter().enumerate() {
      let register = *base + offset;
      let (op, a, b, c, _) = self.ins(first + offset)?;
      if a != register
        || !(matches!(
          op,
          Op::Move | Op::LoadK | Op::GetUpval | Op::GetGlobal | Op::GetTable
        ) || op == Op::LoadBool && c == 0
          || op == Op::LoadNil && a == b)
      {
        return None;
      }
      let Stmt::Set(lhs, rhs) = producer else {
        return None;
      };
      let ([Expr::Reg(dst)], [value]) = (lhs.as_slice(), rhs.as_slice()) else {
        return None;
      };
      if *dst != register || value.reads() & !Registers::below(*base) != Registers::EMPTY {
        return None;
      }
      values.push(value.clone());
    }
    // Lua interns a field key before the right-hand side of the
    // assignment. Earlier values can instead belong to separate locals.
    let references = self.first_constant_references();
    if self.has_external_entry(first, pc + 1)
      || !crate::simplify::assignment_constants_in_order(
        &body[..previous],
        to.as_slice(),
        &values,
        self.f.constant_pool(),
        |index| references.get(index).is_some_and(|&pc| pc < first),
      )
    {
      return None;
    }
    body.truncate(previous);
    *from = values;
    Some(())
  }

  fn discarded_call_after_constructor(
    &self,
    pc: usize,
    end: usize,
    body: &[Stmt],
    target: &Expr,
    base: usize,
  ) -> Option<(usize, Expr, Vec<Expr>)> {
    let Expr::Field(receiver, key) = target else {
      return None;
    };
    let (Expr::Reg(receiver), Expr::K(_)) = (receiver.as_ref(), key.as_ref()) else {
      return None;
    };
    let captured = self.captured_at(pc);
    let frame = !Registers::below(*receiver);
    if *receiver + 1 != base
      || pc + 1 >= end
      || !matches!(self.ins(pc.checked_sub(1)?), Some((Op::Call, call, _, 1, _)) if call == base + 1)
      || self.assignment_reuse_base(pc + 1, end, false) != Some(*receiver)
      || (self.live_at(pc + 1) | captured) & frame != Registers::EMPTY
    {
      return None;
    }
    let table = body
      .iter()
      .rposition(|stmt| stmt.table_destination() == Some(base))?;
    let start = table.checked_sub(1)?;
    let first = (pc.saturating_sub(32)..pc)
      .rev()
      .find(|&at| matches!(self.ins(at), Some((Op::NewTable, dst, ..)) if dst == base))?
      .checked_sub(1)?;
    let [Stmt::Set(to, from), setup @ .., Stmt::Call {
      base: call,
      expression,
    }] = &body[start..]
    else {
      return None;
    };
    let ([Expr::Reg(dst)], [global @ Expr::Global(name)]) = (to.as_slice(), from.as_slice()) else {
      return None;
    };
    if dst != receiver
      || *call != base + 1
      || !matches!(self.ins(first), Some((Op::GetGlobal, dst, _, _, bx)) if dst == *receiver && bx == *name)
      || self.has_external_entry(first, pc + 1)
    {
      return None;
    }
    // Fold the table and call together to preserve the evaluation of both
    // RHS expressions before the target field is written.
    let mut setup = setup
      .iter()
      .map(|stmt| match stmt {
        Stmt::Set(to, from) => Some(Stmt::Set(to.clone(), from.clone())),
        Stmt::List(slot, offset, values) => Some(Stmt::List(*slot, *offset, values.clone())),
        _ => None,
      })
      .collect::<Option<Vec<_>>>()?;
    setup.push(Stmt::synthetic_return(vec![
      Expr::Reg(base),
      expression.clone(),
    ]));
    crate::simplify::block(
      &mut setup,
      self.f,
      captured,
      Registers::below(base),
      self.optimization,
      Default::default(),
    );
    let [Stmt::Return { values, .. }] = setup.as_mut_slice() else {
      return None;
    };
    if !matches!(values.as_slice(), [Expr::Table { base: table, remaining_records: 0, .. }, Expr::Call(..) | Expr::Method(..)] if *table == base)
      || values
        .iter()
        .any(|value| value.reads() & frame != Registers::EMPTY)
    {
      return None;
    }
    let target = Expr::Field(Box::new(global.clone()), key.clone());
    let references = self.first_constant_references();
    crate::simplify::assignment_constants_in_order(
      &body[..start],
      std::slice::from_ref(&target),
      values,
      self.f.constant_pool(),
      |index| references.get(index).is_some_and(|&pc| pc < first),
    )
    .then(|| (start, target, std::mem::take(values)))
  }
}
