//! Recover register reservations left by initializers and parallel copies.

use super::super::frames::{
  AnalyzeEntryBranchFrame, AnalyzeEntryGuardFrame, AnalyzeInitializerFrame,
};
use crate::bytecode::{Arity, Exit, Operand, Operation, RegisterValue, Store, Test};
use crate::dialect::EntryNils;
use crate::ir::{Expr, Lift, LocalScopeEnd, Stmt};
use crate::pass::{Analyze, Plan, Transform};
use crate::registers::{range, slot, Registers};
use crate::simplify::{
  captures_reusing_branch_slots, count_scoped_nil, scope_initializers, RecoverCapturedFrameScopes,
  RecoverLiteralFrameScopes, ReleaseGuardTemporaries, ScopeReservations,
};
use crate::source::OptimizationLevel;

mod guards;
mod nil_operands;

use nil_operands::AnalyzeNilOperands;

pub(super) struct NilReservations {
  implicit: Registers,
  explicit: Registers,
  writes: [usize; 256],
  unread: Vec<(usize, Registers)>,
}

pub(super) struct AnalyzeEntryNilAfterPrefix;

impl Analyze<&Lift<'_>> for AnalyzeEntryNilAfterPrefix {
  type Facts = Option<usize>;

  fn analyze(&self, lift: &Lift<'_>) -> Self::Facts {
    if lift.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    if let Some(free) = lift.tested_nil_slot(0) {
      return Some(free);
    }
    if lift.f.compiler.entry_nils == EntryNils::Implicit {
      if let Some(end) = implicit_entry_frame(lift, lift.f.argument_slots()) {
        return Some(end);
      }
    }
    if lift.f.signature.varargs.is_variadic() {
      return None;
    }
    let parameters = usize::from(lift.f.signature.parameters);
    let prefix = comparison_prefix(lift);
    if prefix == 0 {
      if lift.f.compiler.entry_nils == EntryNils::Implicit {
        // TESTSET and its fallback both write the first non-nil slot.
        if let Some(test) = lift.test_set_for_lift(0) {
          let first = test.copy.destination;
          if first > parameters
            && test.copy.source < parameters
            && lift.graph.value_destination(2) == Some(first)
          {
            return Some(first);
          }
        }
      }
      return entry_nil_after_parameter_copies(lift, parameters)
        .or_else(|| entry_nil_after_parameter_setup(lift, parameters));
    }
    let first = lift.f.initial_write_base(prefix);
    if lift.f.compiler.entry_nils == EntryNils::Implicit {
      // TESTSET copying the first loaded value down to a lower slot
      // proves that the destination was already allocated at entry.
      if let Some(base) = first.filter(|&base| base > parameters) {
        if lift
          .test_set_for_lift(prefix + 1)
          .is_some_and(|test| test.copy.source == base && test.copy.destination < base)
        {
          return Some(base);
        }
      }
    }
    entry_nil_before_clear(lift, parameters, prefix)
      .or_else(|| AnalyzeEntryBranchFrame.analyze((lift, 0)))
      .or_else(|| AnalyzeEntryGuardFrame.analyze((lift, 0)))
      .or_else(|| {
        if lift.f.compiler.entry_nils == EntryNils::Explicit {
          return None;
        }
        // Lua 5.1 omits leading nil loads. A path that skips the
        // initializer can expose more of the prefix by reading a
        // higher local before its first write.
        let live = lift.live_at(0).iter().last().map(|slot| slot + 1);
        first
          .max(live)
          .filter(|&base| base > parameters && base <= usize::from(lift.f.signature.stack))
      })
  }
}

fn incoming_tests(lift: &Lift<'_>, incoming: usize) -> Option<usize> {
  let start = comparison_prefix(lift);
  for pc in (0..start).step_by(2) {
    if lift.graph.at(pc)?.flow.reads & !Registers::below(incoming) != Registers::EMPTY
      || lift.plain_jump_target(pc + 1)? <= pc + 1
    {
      return None;
    }
  }
  Some(start)
}

// Lua 5.1 can skip an initial LOADNIL, even in a vararg function.
// After tests of incoming values, the first operand can reveal a
// gap. Keep its base, the next instruction and any receiver slot.
pub(super) fn entry_operand(lift: &Lift<'_>) -> Option<(usize, usize, usize)> {
  if lift.f.compiler.entry_nils != EntryNils::Implicit {
    return None;
  }
  let incoming = lift.f.argument_slots();
  let start = incoming_tests(lift, incoming)?;
  let load = lift.graph.lift(start).ok()?;
  let (base, receiver) = match load.operation {
    Operation::Load { destination, .. } => (destination, 0),
    Operation::Method { destination, .. } => (destination, 1),
    _ => return None,
  };
  if base <= incoming {
    return None;
  }
  Some((base, load.end, receiver))
}

pub(super) fn entry_call(lift: &Lift<'_>) -> Option<(usize, usize, Arity)> {
  let (base, start, receiver) = entry_operand(lift)?;
  let (end, results) = super::super::frames::call_with_fixed_arguments(
    lift,
    start,
    lift.f.code.len(),
    base,
    receiver,
  )?;
  Some((base, end, results))
}

fn implicit_entry_frame(lift: &Lift<'_>, parameters: usize) -> Option<usize> {
  use crate::bytecode::Op;

  if lift.loop_headers().contains_key(&0) {
    return None;
  }
  let (op, destination, ..) = lift.ins(0)?;
  // A statement call starts above every local, including implicit
  // nils in a vararg function. When a call produces results the gap
  // could instead hold operands, as in `return nil, f()`.
  if let Some((base, _, results)) = entry_call(lift) {
    if results == Arity::Fixed(0) || matches!(op, Op::Test | Op::Eq | Op::Lt | Op::Le) {
      return Some(base);
    }
  }
  if lift.f.signature.varargs.is_variadic() || matches!(op, Op::Test | Op::Eq | Op::Lt | Op::Le) {
    if let Some(base) = guards::entry_frame(lift, parameters) {
      return Some(base);
    }
  }
  if op == Op::LoadNil && destination >= parameters {
    // Lua 5.1 omits an entry clear above the active locals. An emitted
    // clear therefore writes an existing local. With no other allocations
    // the stack size also records unused slots above the last write.
    let (last, prefix) = lift.f.code.split_last()?;
    let only_clears = matches!(crate::bytecode::fields(*last), (Op::Return, _, 1, ..))
      && prefix.iter().all(|word| word.op == Op::LoadNil);
    return Some(if only_clears {
      usize::from(lift.f.signature.stack)
    } else {
      destination + 1
    });
  }
  // A store or calculation can update a lower slot before all the
  // implicit locals have been read. Keep every incoming operand in place.
  if (op.is_operator() || matches!(op, Op::SetTable | Op::Move))
    && lift.graph.at(0)?.flow.reads & !Registers::below(parameters) != Registers::EMPTY
  {
    let last = lift.live_at(0).iter().last()?;
    return Some((last + 1).max(lift.f.initial_write_base(0).unwrap_or(0)));
  }
  None
}

fn entry_nil_after_parameter_copies(lift: &Lift<'_>, parameters: usize) -> Option<usize> {
  let mut next_local = parameters;
  let mut pc = 0;
  while let Ok(instruction) = lift.graph.lift(pc) {
    if instruction.exit != Exit::Next
      || !matches!(instruction.operation,
        Operation::Load { destination, value: RegisterValue::Copy(source) }
          if destination == next_local && source < parameters)
    {
      break;
    }
    pc = instruction.end;
    next_local += 1;
  }
  if pc == 0 || lift.f.initial_write_base(pc)? <= next_local {
    return None;
  }
  // An entry declaration can reserve an entire nil group before the
  // parameter copies. A later initializer above the copies exposes the gap.
  let end = lift.f.code.len();
  (AnalyzeInitializerFrame { end })
    .analyze((lift, pc))
    .filter(|_| !lift.has_external_entry(0, pc + 1))
}

fn entry_nil_before_clear(lift: &Lift<'_>, parameters: usize, prefix: usize) -> Option<usize> {
  let input = |operand| match operand {
    Operand::Register(register) => register < parameters,
    Operand::Constant(index) => index < lift.f.constants.len(),
  };
  let stack = usize::from(lift.f.signature.stack);
  let clear = lift.graph.lift(prefix).ok()?;
  let Operation::Clear { first, last } = clear.operation else {
    return None;
  };
  if first <= parameters || first > last || last >= stack {
    return None;
  }
  for pc in (0..prefix).step_by(2) {
    let test = lift.graph.lift(pc).ok()?;
    let reads_inputs = match test.operation {
      Operation::Test(Test::Compare { left, right, .. }) => input(left) && input(right),
      Operation::Test(Test::Truth { register, .. }) => register < parameters,
      _ => false,
    };
    let jump = lift.graph.lift(pc + 1).ok()?;
    if !reads_inputs
      || !matches!(jump.exit, Exit::Jump(target)
          if target > jump.pc && lift.graph.at(target).is_some())
    {
      return None;
    }
  }
  // The guard emitted only tests of incoming values. Any locals below
  // this first clear had to reserve their slots before the guard.
  Some(first)
}

fn entry_nil_after_parameter_setup(lift: &Lift<'_>, parameters: usize) -> Option<usize> {
  let non_parameters = !Registers::below(parameters);
  let mut pc = 0;
  loop {
    let instruction = lift.graph.lift(pc).ok()?;
    if matches!(instruction.operation, Operation::Test(_)) {
      return AnalyzeEntryBranchFrame
        .analyze((lift, pc))
        .or_else(|| AnalyzeEntryGuardFrame.analyze((lift, pc)));
    }
    let flow = lift.graph.at(pc)?.flow;
    let [Some((next, writes)), None] = flow.successors else {
      return None;
    };
    if instruction.exit != Exit::Next {
      return None;
    }
    if !matches!(
      instruction.operation,
      Operation::Load { .. } | Operation::Clear { .. } | Operation::Store(_)
    ) || (flow.reads | writes) & non_parameters != Registers::EMPTY
    {
      // In-place operations on the parameters leave the initial nil
      // slots untouched until the first write above the input frame.
      let base = lift.f.initial_write_base(pc)?;
      let stack = usize::from(lift.f.signature.stack);
      return (pc != 0 && (parameters + 1..stack).contains(&base)).then_some(base);
    }
    pc = next;
  }
}

pub(super) struct ReleaseEntryLocals;

struct PlanEntryScopeExits;

struct EntryScopeExit {
  end: usize,
  locals: Registers,
}

impl Plan<(&[Stmt], Registers)> for PlanEntryScopeExits {
  type Output = Vec<EntryScopeExit>;

  fn plan(&self, (body, mut entry): (&[Stmt], Registers)) -> Self::Output {
    if entry == Registers::EMPTY {
      return Vec::new();
    }
    let future = body.iter().rev().scan(Registers::EMPTY, |used, statement| {
      *used |= statement.free_registers();
      Some(*used)
    });
    let future: Vec<_> = future.collect();
    let mut exits = Vec::new();
    for (index, (statement, used)) in body
      .iter()
      .zip(future.into_iter().rev())
      .enumerate()
      .skip(1)
    {
      let Some(base) = leading_operand_frame(statement) else {
        continue;
      };
      let reused = !Registers::below(base);
      let released = entry & reused;
      // A call or iterator allocates above the active locals. An earlier
      // binding in that frame can end here if the remaining code only
      // uses slots below it or introduces a new lexical scope for them.
      // A result with its own operand frame can take this slot when it
      // does not read the previous binding.
      let new_result = matches!(statement, Stmt::Set(to, values)
        if matches!((to.as_slice(), values.as_slice()),
          ([Expr::Reg(dst)], [value])
          if *dst == base && value.frame_base() == Some(base) && !value.reads().contains(base)));
      let remaining = used & reused;
      if released == Registers::EMPTY {
        continue;
      }
      // Several results may start here. The higher slots must also
      // be written on every path before any use of their old values.
      let replaces_frame = new_result
        && (remaining == slot(base)
          || crate::simplify::before(&body[index..], Registers::EMPTY, Registers::ALL) & reused
            == Registers::EMPTY);
      if remaining == Registers::EMPTY || replaces_frame {
        // A prior closure may have forced a lower entry slot to be
        // redeclared after CLOSE. A new inner scope would hide that
        // binding on exit. Later captures refer to the new lifetime.
        if crate::simplify::captures(&body[..index]) & (entry | reused) != Registers::EMPTY {
          break;
        }
        exits.push(EntryScopeExit {
          end: index,
          locals: released,
        });
        entry &= !released;
      }
    }
    exits
  }
}

impl Transform<(&mut Vec<Stmt>, &mut Registers)> for ReleaseEntryLocals {
  type Output = ();

  fn apply(&self, (body, entry): (&mut Vec<Stmt>, &mut Registers)) {
    let exits = PlanEntryScopeExits.plan((body.as_slice(), *entry));
    if exits.is_empty() {
      return;
    }
    let mut statements = std::mem::take(body).into_iter();
    let mut previous = 0;
    for EntryScopeExit { end, locals } in exits {
      body.extend(statements.by_ref().take(end - previous));
      preserve_entry_assignment(body, locals);
      // The first initializer may start immediately above implicit
      // nils. Hoisting those results above the new block would swap
      // their slots with the omitted declarations.
      if let Some(group) = body.first().and_then(Stmt::local_initializer) {
        if locals.iter().last().map(|r| r + 1) == group.iter().next() {
          let nested = Stmt::locals(group, std::mem::take(body));
          body.push(nested);
        }
      }
      let scope = Stmt::Locals(locals, std::mem::take(body), LocalScopeEnd::BeforeReuse);
      body.push(scope);
      previous = end;
      *entry &= !locals;
    }
    body.extend(statements);
  }
}

pub(super) fn preserve_entry_assignment(body: &mut Vec<Stmt>, locals: Registers) {
  // A call above an implicit entry local must still assign into an
  // existing slot after the declaration moves into the block.
  if matches!(body.first(), Some(Stmt::Set(to, values))
        if matches!((to.as_slice(), values.as_slice()),
          ([Expr::Reg(dst)], [Expr::Call(_, _, top) | Expr::Method(_, _, _, top)])
          if locals == slot(*dst) && *top == *dst + 1))
  {
    let targets = locals.iter().map(Expr::Reg).collect();
    body.insert(0, Stmt::assign(targets, vec![Expr::Nil]));
  }
}

fn leading_operand_frame(statement: &Stmt) -> Option<usize> {
  match statement {
    // Tail calls have a separate pass that nests the later declarations
    // inside the entry bindings in their original register order.
    Stmt::Return { values, .. }
      if matches!(values.as_slice(), [Expr::Spread(call)]
      if matches!(call.as_ref(), Expr::Call(..) | Expr::Method(..))) =>
    {
      None
    }
    Stmt::If(..) | Stmt::ElseIf(..) => crate::simplify::branch_frame(statement)
      .or_else(|| crate::simplify::guarded_return_base(statement)),
    _ => crate::simplify::operand_frame_base(statement),
  }
}

pub(super) struct AnalyzeNilReservations<'lift, 'code> {
  pub lift: &'lift Lift<'code>,
  pub reference_frames: &'lift [crate::ir::ReferenceFrame],
  pub incoming: usize,
  pub entry_after_prefix: Option<usize>,
}

pub(super) fn lookup_destination(op: Operation<'_>) -> Option<usize> {
  match op {
    Operation::Load {
      destination,
      value:
        RegisterValue::Field { .. } | RegisterValue::UpvalueField { .. } | RegisterValue::Global(_),
    } => Some(destination),
    _ => None,
  }
}

// When a lookup starts the first captured initializer, fresh nils
// below it only shift the whole expression. Check every path to its
// closure. No operand can use the gap, and no callee can leave a
// temporary for a later lookup to see.
pub(super) fn captured_initializer(
  lift: &Lift<'_>,
  start: usize,
  dst: usize,
  reaches_callback: impl Fn(usize) -> bool,
) -> bool {
  let gap = range(lift.f.argument_slots(), dst);
  if !lift.all_captures.contains(dst) || lift.live_at(start) & gap != Registers::EMPTY {
    return false;
  }
  let mut join = start;
  for (pc, step) in lift.graph.iter().skip_while(|(pc, _)| *pc < start) {
    match step.operation {
      Operation::Closure { .. } => {
        return pc >= join
          && step.flow.reads.contains(dst)
          && !reaches_callback(pc)
          && !lift.has_external_entry(0, step.end);
      }
      Operation::Load { .. } | Operation::Test(Test::Truth { .. }) | Operation::Jump => {}
      Operation::Call { callee, .. } if callee >= dst && !reaches_callback(pc) => {}
      _ => return false,
    }
    if step.flow.reads & gap != Registers::EMPTY
      || step.possible_writes() & Registers::below(dst) != Registers::EMPTY
    {
      return false;
    }
    for &(next, _) in step.flow.successors.iter().flatten() {
      if next <= pc {
        return false;
      }
      join = join.max(next);
    }
  }
  false
}

impl AnalyzeNilReservations<'_, '_> {
  // The highest nil in a group can be live even though a lower
  // sibling is unread. Trimming it would shift the next call down
  // and change which of its temporaries a later lookup can see.
  fn call_above_clear(&self, pc: usize, base: usize) -> Option<bool> {
    let load = self.lift.graph.at(pc)?;
    let receiver = match load.operation {
      Operation::Load { destination, .. } if destination == base => 0,
      Operation::Method { destination, .. } if destination == base => 1,
      _ => return None,
    };
    let (end, _) = super::super::frames::call_with_fixed_arguments(
      self.lift,
      load.end,
      self.lift.f.code.len(),
      base,
      receiver,
    )?;
    Some(self.reference_frames.get(end)?.reaches_callback)
  }

  // A lookup above a clear can use a temporary even if the initial
  // nil is never read. A later callback can observe what it overwrites.
  fn allows_replacement(&self, pc: usize, end: usize, first: usize, last: usize) -> bool {
    let readable = self.lift.optimization == OptimizationLevel::Readable;
    let Some(frame) = self.reference_frames.get(pc) else {
      return readable;
    };
    if frame.reserves_operand
      || first < last
        && frame.reaches_callback
        && self.call_above_clear(end, last + 1) == Some(true)
    {
      return false;
    }
    let Some((next, dst)) = self
      .lift
      .graph
      .at(end)
      .and_then(|next| lookup_destination(next.operation).map(|dst| (next, dst)))
    else {
      return readable;
    };
    if dst == last + 1
      && self
        .reference_frames
        .get(next.end)
        .is_some_and(|f| f.reaches_callback)
    {
      return readable
        && pc == 0
        && first == self.lift.f.argument_slots()
        && captured_initializer(self.lift, end, dst, |p| {
          self.reference_frames[p].reaches_callback
        });
    }
    // Even a function that preserves its layout can initialize a
    // fresh slot in place. The lookup writes after __index returns,
    // so the clear cannot be releasing any earlier object here.
    readable
      || first == last
        && dst == first
        && usize::from(frame.top) <= first
        && next.flow.reads & !Registers::below(first) == Registers::EMPTY
        && !self.lift.has_external_entry(pc, next.end)
  }
}

impl Analyze<&[Stmt]> for AnalyzeNilReservations<'_, '_> {
  type Facts = NilReservations;

  fn analyze(&self, body: &[Stmt]) -> Self::Facts {
    let Self {
      lift,
      incoming,
      entry_after_prefix,
      ..
    } = *self;
    let prefix = comparison_prefix(lift);
    let entry_base = if prefix == 0 {
      lift.attempt.entry_assignment_base
    } else {
      None
    };
    let entry = range(
      incoming,
      entry_base
        .or(entry_after_prefix)
        .or_else(|| lift.f.initial_write_base(prefix))
        .unwrap_or(incoming),
    );
    let missing_entry = if prefix == 0 {
      Registers::EMPTY
    } else {
      body
        .iter()
        .fold(entry, |missing, stmt| missing & !stmt.free_registers())
    };
    let assignment_nils: std::collections::HashSet<_> =
      lift.attempt.assignment_nils.iter().copied().collect();
    let mut result = NilReservations {
      implicit: entry,
      explicit: Registers::EMPTY,
      writes: [0; 256],
      unread: Vec::new(),
    };
    for (pc, _) in lift.graph.iter() {
      let Ok(instruction) = lift.graph.lift(pc) else {
        continue;
      };
      match instruction.operation {
        Operation::Clear { first, last } => {
          // Prove the value dead across all successors, including loop
          // back edges. Scope recovery will distinguish a fresh declaration
          // from a clear that releases an existing reference.
          if self.allows_replacement(pc, instruction.end, first, last) {
            // A single LOADNIL can initialize both live and dead locals.
            // A closure that is created after a replacement write
            // cannot read the initial nil. Keep captures already open
            // on any incoming edge, including earlier iterations.
            let dead =
              range(first, last + 1) & !(lift.captured_at(pc) | lift.live_at(instruction.end));
            if dead != Registers::EMPTY {
              result.unread.push((pc, dead));
            }
          }
          if assignment_nils.contains(&pc)
            || AnalyzeNilOperands.analyze((lift, pc, first..=last))
            || nil_passed_to_consumer(lift, instruction.end, first, last)
          {
            continue;
          }
          if let Some(writes) = result.writes.get_mut(first..=last.min(255)) {
            writes.iter_mut().for_each(|count| *count += 1);
          }
          result.explicit |= range(first, last + 1);
        }
        // Propagation can leave the move's source as the only remaining read.
        Operation::Load {
          destination,
          value: RegisterValue::Copy(source),
        } if missing_entry.contains(destination) => result.implicit |= slot(source),
        _ => {}
      }
    }
    result
  }
}

impl NilReservations {
  fn reusable_slots(&self, body: &[Stmt]) -> Registers {
    if self.explicit & !self.implicit == Registers::EMPTY {
      return Registers::EMPTY;
    }
    let mut scoped = [0; 256];
    count_scoped_nil(body, &mut scoped);
    self.writes.iter().zip(scoped).enumerate().fold(
      Registers::EMPTY,
      |slots, (register, (writes, scoped))| {
        if *writes > 0 && *writes == scoped && !self.implicit.contains(register) {
          slots | slot(register)
        } else {
          slots
        }
      },
    )
  }
}

// A new declaration can start by loading a literal into a register
// whose previous binding ended at that very instruction. Only use the
// boundary when debug information records distinct names for the slot.
fn binding_changes(lift: &Lift<'_>) -> Vec<(usize, usize)> {
  let mut previous = vec![None; usize::from(lift.f.signature.stack)];
  let mut changes = Vec::new();
  for (slot, name, start, end) in lift.f.local_slots() {
    if start >= end
      || end > lift.f.code.len() as u64
      || lift.f.language.global_identifier(name).is_none()
    {
      continue;
    }
    if let Some((old, finish)) = previous[slot].replace((name, end)) {
      if old != name && finish <= start {
        changes.push((finish as usize, slot));
      }
    }
  }
  changes.sort_unstable();
  changes
}

pub(super) struct RecoverDeclarations<'lift, 'code> {
  pub lift: &'lift Lift<'code>,
  pub outer: Registers,
  pub incoming: Registers,
}

impl Transform<(&mut Vec<Stmt>, NilReservations)> for RecoverDeclarations<'_, '_> {
  type Output = ();

  fn apply(&self, (body, nil): (&mut Vec<Stmt>, NilReservations)) {
    let Self {
      lift,
      outer,
      incoming,
    } = *self;
    let roundtrip = lift.optimization == OptimizationLevel::Roundtrip;
    let reserved = nil.implicit | nil.explicit;
    let copied_results = copied_result_sites(lift, reserved);
    let binding_changes = if roundtrip || lift.f.locals.is_empty() {
      Vec::new()
    } else {
      binding_changes(lift)
    };
    let reservations = ScopeReservations {
      changes: &binding_changes,
      entry: nil.implicit,
      revisit: false,
      // Only an implicit entry local occupies its slot throughout the
      // function. A LOADNIL can be an operand or initialize a binding in
      // just one branch. In round-trip mode we retain those writes and
      // determine their scope from the surrounding statements.
      nil: if roundtrip { nil.implicit } else { reserved },
      copied_results: &copied_results,
      captured: lift.all_captures,
      keep_nil_declarations: roundtrip,
      fresh_closures: lift.f.compiler.closure_target == crate::dialect::ClosureTarget::FreshSlot,
      unread_nils: &nil.unread,
    };
    if roundtrip {
      // Only implicit nils occupy a slot on entry. The guard pass sees
      // explicit declarations in order, including those inside an arm.
      ReleaseGuardTemporaries {
        occupied: incoming | nil.implicit,
        captured: lift.all_captures,
      }
      .apply(body);
      RecoverLiteralFrameScopes {
        incoming: incoming | nil.implicit,
      }
      .apply(body);
    }
    RecoverCapturedFrameScopes {
      incoming: incoming | nil.implicit,
      captured: outer & lift.all_captures,
      fresh_closures: reservations.fresh_closures,
    }
    .apply(body);
    let reused =
      captures_reusing_branch_slots(body, incoming | nil.implicit, outer & lift.all_captures);
    let outer = outer & !reused;
    // Lua 5.1 can leave the initial nils implicit. Only the first store
    // can use this proof, before control flow or a call can expose a slot.
    if !roundtrip
      && nil.implicit != Registers::EMPTY
      && lift.f.compiler.entry_nils != EntryNils::Explicit
    {
      if let Some(first) = body.first_mut() {
        first.allow_parallel_initializer(
          nil.implicit & !(outer | lift.all_captures | lift.live_at(0)),
        );
      }
    }
    if !binding_changes.is_empty() && lift.f.compiler.entry_nils == EntryNils::Implicit {
      // An entry local read before its first write begins at nil.
      // Materialize that binding so a later declaration can reuse its slot.
      let first = lift.graph.value_destination(0).unwrap_or(0);
      // A recovered close scope may already declare the initial
      // binding. Its slot is free again after the block.
      let live = lift.live_at(0)
        & range(lift.f.argument_slots(), first)
        & !incoming
        & crate::simplify::before(body, Registers::EMPTY, Registers::ALL);
      let mut prefix = Registers::EMPTY;
      for &(_, r) in &binding_changes {
        if live.contains(r) {
          prefix |= slot(r);
        }
      }
      body.splice(
        ..0,
        prefix.iter().map(|r| {
          let mut declaration = Stmt::assign(vec![Expr::Reg(r)], vec![Expr::Nil]);
          if let Stmt::Set(targets, _) = &mut declaration {
            targets.declaration = Some(0);
          }
          declaration
        }),
      );
    }
    scope_initializers(body, outer, Some(incoming), reservations);
    // The first pass can wrap an initializer in a new block. Revisit its
    // nested statements once the enclosing declarations are known, even
    // when an earlier simplification has removed the initial nil writes.
    let revisit = body.iter().any(|stmt| {
      matches!(
        stmt,
        Stmt::Locals(..)
          | Stmt::If(..)
          | Stmt::ElseIf(..)
          | Stmt::For(..)
          | Stmt::Each(..)
          | Stmt::While(..)
          | Stmt::Repeat(..)
      )
    });
    let reusable = if roundtrip {
      Registers::EMPTY
    } else {
      nil.reusable_slots(body)
    };
    let released_captures =
      outer & !incoming & lift.all_captures & !crate::simplify::captures(body);
    if revisit || reusable != Registers::EMPTY || released_captures != Registers::EMPTY {
      scope_initializers(
        body,
        outer & !released_captures,
        Some(incoming),
        ScopeReservations {
          nil: reservations.nil & !reusable,
          revisit: true,
          ..reservations
        },
      );
    }
  }
}

fn comparison_prefix(lift: &Lift<'_>) -> usize {
  let mut prefix = 0;
  while lift.graph.lift(prefix).is_ok_and(|instruction| {
    matches!(
      instruction.operation,
      Operation::Test(Test::Compare { .. } | Test::Truth { .. })
    )
  }) && lift
    .graph
    .lift(prefix + 1)
    .is_ok_and(|instruction| matches!(instruction.operation, Operation::Jump))
  {
    prefix += 2;
  }
  prefix
}

fn nil_passed_to_consumer(lift: &Lift<'_>, pc: usize, first: usize, last: usize) -> bool {
  let Ok(next) = lift.graph.lift(pc) else {
    return false;
  };
  match next.operation {
    Operation::Store(Store::Global { source, .. } | Store::Upvalue { source, .. }) => {
      first == last && first == source
    }
    Operation::Return(values) => last.checked_sub(first).is_some_and(|range_len| {
      values.first == first
        && values.count == Arity::Fixed(range_len + 1)
        && (range_len == 0 || lift.optimization == OptimizationLevel::Roundtrip)
    }),
    _ => false,
  }
}

// Record the end of each producer in instruction order. The same
// register window can later receive an independent local declaration.
fn copied_result_sites(lift: &Lift<'_>, reserved: Registers) -> Vec<usize> {
  let mut sites = Vec::new();
  for (pc, _) in lift.graph.iter() {
    let Ok(instruction) = lift.graph.lift(pc) else {
      continue;
    };
    let (base, results) = match instruction.operation {
      Operation::Call {
        callee,
        results: Arity::Fixed(count),
        ..
      } => (callee, count),
      Operation::Vararg(values) => match values.count {
        Arity::Fixed(count) => (values.first, count),
        Arity::Open => continue,
      },
      _ => continue,
    };
    if results < 2 {
      continue;
    }
    let copied = (0..results).all(|index| {
      lift.graph.lift(instruction.end + index).is_ok_and(|next| matches!(
        next.operation,
        Operation::Load { destination, value: RegisterValue::Copy(source) }
          if destination < base && reserved.contains(destination) && source == base + results - 1 - index
      ))
    });
    if copied {
      sites.push(instruction.end);
    }
  }
  sites
}

// Lua 5.1 merges successive LOADNILs starting at the same register,
// except at a block boundary. Preserve the first declaration inside
// its own block if the second one starts a fresh lifetime.
pub(super) fn separate_nils(body: &mut Vec<Stmt>, mut occupied: Registers, readable: bool) {
  fn clear(stmt: &Stmt) -> Option<(usize, usize, Registers)> {
    let Stmt::Set(targets, values) = stmt else {
      return None;
    };
    let ([Expr::Reg(base), ..], [Expr::Nil]) = (targets.as_slice(), values.as_slice()) else {
      return None;
    };
    if !targets.attributes.is_empty() || targets.declares_globals {
      return None;
    }
    let span = targets.range()?;
    let slots = range(*base, *base + targets.len());
    (span.len() == 1 && stmt.local_initializer() == Some(slots))
      .then_some((span.start, *base, slots))
  }
  fn adjacent(stmt: &Stmt, next: &Stmt) -> Option<(Registers, Registers)> {
    let (pc, base, first) = clear(stmt)?;
    let (after, slot, second) = clear(next)?;
    // At entry the first declaration can be implicit. A LOADNIL
    // there already refers to a bound slot.
    (pc > 0 && base == slot && pc + 1 == after).then_some((first, second))
  }

  if !body
    .windows(2)
    .any(|pair| adjacent(&pair[0], &pair[1]).is_some())
  {
    return;
  }
  let mut statements = std::mem::take(body).into_iter().peekable();
  while let Some(stmt) = statements.next() {
    if let Some((first, second)) = statements.peek().and_then(|next| adjacent(&stmt, next)) {
      if first & occupied == Registers::EMPTY {
        if !readable || first & !second != Registers::EMPTY {
          body.push(Stmt::Locals(first, vec![stmt], LocalScopeEnd::BeforeReuse));
        }
        continue;
      }
    }
    occupied |= stmt.free_registers();
    body.push(stmt);
  }
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::*;
  use crate::func::Chunk;
  use crate::TestResult;
  use deluac_vm::mlua::Lua;

  #[test]
  fn extended_list_block_is_not_a_nil_reservation() -> TestResult {
    let lua = Lua::new();
    let bytes = lua.load("return {1, 2}").into_function()?.dump(true);
    let mut chunk = Chunk::decode(&bytes)?;
    let list = chunk
      .main
      .code
      .iter()
      .position(|word| word & 63 == 34)
      .unwrap();
    chunk.main.code[list] &= !(511 << 14);
    // The block number has the same bits as LOADNIL for registers 1 and 2.
    chunk.main.code.insert(list + 1, 3 | (1 << 6) | (2 << 23));
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let nil = AnalyzeNilReservations {
      lift: &lift,
      reference_frames: &[],
      incoming: 0,
      entry_after_prefix: None,
    }
    .analyze(&[][..]);
    assert_eq!(nil.explicit, Registers::EMPTY);
    assert_eq!(nil.writes, [0; 256]);
    Ok(())
  }
}
