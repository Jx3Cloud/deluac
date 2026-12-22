//! Decide when simplifying a write could extend a reference's lifetime.
//!
//! A slot may be dead to the next instruction but still be visible to GC.
//! In particular, a weak table inside a lookup can observe both an omitted
//! clear and a change of the register used for its result.
use crate::bytecode::{
  Arity, GraphInstruction, InstructionGraph, Operand, Operation, RegisterValue, Unary,
};
use crate::ir::{ChoiceFrame, Lift, Stmt};
use crate::pass::Analyze;
use crate::registers::{range, slot, Registers};
use std::collections::VecDeque;

mod callers;
mod guards;
mod layout;
mod local_tests;
mod updates;
mod values;
pub(super) use callers::Callers;
pub(super) use updates::{discard_redundant_updates, fold_register_copies};

pub(super) struct AnalyzeReleases {
  pub has_closing_local: bool,
}

#[derive(Default)]
pub(super) struct ReleasePlan {
  // A dead store or a constant condition can be discarded before
  // simplification. Preserve the frame on the first attempt.
  pub preserve: bool,
  // Lua 5.1 can leave a gap below the first observed operand.
  pub entry_operand: Option<usize>,
  // An uncaptured argument with no writes keeps its value for the
  // entire activation, even when the source never reads it again.
  anchored: Registers,
  // Live writes can survive in the simplified body. Keep their instruction
  // positions until we know whether we have to recover the original frame.
  pending: Vec<(usize, Registers)>,
  // Call bases whose temporary slots can be seen by a later callback.
  observed_calls: Registers,
  pub strings: Vec<usize>,
  // A tested literal or NOT can release an older reference. Only those
  // individual tests must survive the final boolean simplification.
  pub tests: crate::ir::condition::TestObservations,
  pub choice_frame: Option<ChoiceFrame>,
  // One past the highest slot that may hold an earlier reference at
  // each instruction. A callee can leave values up to the frame limit.
  pub reference_frames: Vec<crate::ir::ReferenceFrame>,
  // Calls whose receiver slot can still be observed during __index.
  pub observed_receivers: Registers,
  // Metamethods can run above this function's entire frame. An
  // ordinary call puts its arguments at the top of the active stack.
  pub implicit_call_end: usize,
}

impl ReleasePlan {
  pub(super) fn lost(self, lift: &Lift<'_>, body: &[Stmt]) -> bool {
    layout::lost(lift, body, self.pending, self.observed_calls)
  }
}

#[derive(Default, Clone, Copy)]
struct Site {
  initial: bool,
  join: bool,
  track_overwrite: bool,
  compared_boolean: bool,
  operand_base: usize,
  lowest_write: Option<u8>,
  implicit_callback: bool,
  reaches_callback: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct References {
  slots: Registers,
  // The lowest slot that may still hold an object left by a callee.
  first_temporary: usize,
  observed: bool,
}

impl References {
  const EMPTY: Self = Self {
    slots: Registers::EMPTY,
    first_temporary: usize::MAX,
    observed: false,
  };
}

// Incoming parameters with no writes or captures keep their original
// value live. An extra copy of one cannot be the last strong reference.
fn references(lift: &Lift<'_>, anchored: Registers, sites: &[Site]) -> Vec<Option<References>> {
  let mut before = vec![None; lift.f.code.len()];
  let mut queue = VecDeque::from([0]);
  before[0] = Some(References::EMPTY);
  while let Some(pc) = queue.pop_front() {
    let Some(step) = lift.graph.at(pc) else {
      continue;
    };
    let incoming = before[pc].unwrap_or(References::EMPTY);
    // Scalar writes themselves can disappear, so a later clear still
    // needs to consider every earlier reference on that path.
    for &(next, writes) in step.flow.successors.iter().flatten() {
      let Some(known) = before.get_mut(next) else {
        continue;
      };
      let added = match step.operation {
        Operation::Call {
          callee,
          results: Arity::Open,
          ..
        } => !Registers::below(callee),
        Operation::Load {
          value: RegisterValue::Copy(src),
          ..
        } if anchored.contains(src) => Registers::EMPTY,
        Operation::Load {
          value:
            RegisterValue::Boolean(_)
            | RegisterValue::Constant(_)
            | RegisterValue::Unary {
              operator: Unary::Not,
              ..
            },
          ..
        } => Registers::EMPTY,
        Operation::Call { .. }
        | Operation::IteratorStep { .. }
        | Operation::NewTable { .. }
        | Operation::Closure { .. }
        | Operation::Load { .. }
        | Operation::Vararg(..)
        | Operation::Method { .. }
        | Operation::TestSet(..) => writes,
        _ => Registers::EMPTY,
      };
      let prior = known.unwrap_or(References::EMPTY);
      // The callee's own stack starts above the function. Its return
      // values are already represented by the explicit writes.
      let base = match step.operation {
        Operation::Call { callee, .. } => callee + 1,
        Operation::IteratorStep { base, .. } => base + lift.f.compiler.loops.generic_index,
        _ => usize::MAX,
      };
      let merged = References {
        slots: prior.slots | incoming.slots | added,
        first_temporary: prior
          .first_temporary
          .min(incoming.first_temporary)
          .min(base),
        observed: prior.observed
          || incoming.observed
          || incoming.first_temporary <= usize::from(lift.f.signature.stack)
            && sites[pc].implicit_callback,
      };
      if *known != Some(merged) {
        *known = Some(merged);
        queue.push_back(next);
      }
    }
  }
  before
}

// A metamethod runs above the caller's entire frame, while an
// explicit call starts at its callee slot. Equality against a
// primitive constant cannot invoke __eq.
fn implicit_callback(op: Operation, has_closing_local: bool) -> bool {
  use crate::bytecode::{Comparison, Operand::Constant, Test};
  match op {
    Operation::Call { .. } | Operation::TailCall { .. } => false,
    // A plain CLOSE only detaches captures. A to-be-closed local
    // can run Lua above the whole frame, even on an earlier iteration.
    Operation::Close(_) => has_closing_local,
    Operation::Test(Test::Compare {
      operator: Comparison::Equal,
      left,
      right,
      ..
    }) if matches!(left, Constant(_)) || matches!(right, Constant(_)) => false,
    _ => may_invoke(op),
  }
}

// A choice can overwrite a slot via TESTSET. Tests can also use
// temporaries that release a dead reference before a metamethod.
// Shrinking the frame lets that metamethod reuse a callee's slots.
fn last_choice_observer(
  lift: &Lift<'_>,
  before: &[Option<References>],
  top: usize,
  sites: &[Site],
) -> Option<(usize, bool)> {
  let mut tested = false;
  let mut observes = false;
  let mut exposed = false;
  let mut observes_temporary = false;
  let mut last = None;
  for (pc, step) in lift.graph.iter() {
    let Some(refs) = before[pc] else { continue };
    // Ignore unreachable back edges after break and return. Otherwise
    // the last comparison in the function looks observable by every loop.
    if may_invoke(step.operation)
      || step
        .flow
        .successors
        .iter()
        .flatten()
        .any(|&(next, _)| next <= pc)
    {
      last = Some(pc);
    }
    if matches!(step.operation, Operation::Test(_) | Operation::TestSet(..)) {
      exposed |= step.possible_writes() & refs.slots != Registers::EMPTY;
      tested |= refs.slots & !lift.live_at(pc) != Registers::EMPTY;
    }
    if sites[pc].implicit_callback {
      observes_temporary |= refs.first_temporary <= top;
      observes = true;
    }
  }
  last
    .filter(|_| exposed || observes_temporary || tested && observes)
    .map(|last| (last, observes_temporary))
}

// A literal jump may skip the only operand reserving the top slot.
// An open result list can extend past the frame. VARARG still needs
// its first destination, even when the caller supplied no arguments.
fn choice_frame(
  lift: &Lift<'_>,
  before: &[Option<References>],
  top: usize,
  sites: &[Site],
) -> Option<ChoiceFrame> {
  let (last_observer, observes_temporary) = last_choice_observer(lift, before, top, sites)?;
  let mut last_reservation = None;
  let mut last_reachable_reservation = None;
  for (pc, step) in lift.graph.iter() {
    let reserves = match step.operation {
      Operation::Vararg(values) => values.first == top,
      Operation::Call { arguments, .. } | Operation::TailCall { arguments, .. } => {
        matches!(arguments.count, Arity::Fixed(n) if arguments.first + n > top)
      }
      _ => false,
    };
    if reserves || step.possible_writes().contains(top) {
      if before[pc].is_some() {
        last_reachable_reservation = Some(pc);
      }
      last_reservation = Some(pc);
    }
  }
  Some(ChoiceFrame {
    observes_temporary,
    last_observer,
    last_reservation,
    last_reachable_reservation,
  })
}

// Track the first use and unconditional overwrites up to the next
// possible effect. Moving the next call down into the result group is
// safe for an initial clear when it writes the entire group.
#[derive(Default)]
struct Following {
  operands: Registers,
  copied: Registers,
  concat_operands: Registers,
  overwritten: Registers,
  effect: usize,
}

impl Following {
  // A dead local immediately below the call fixes the slot used
  // for a copy of a live argument. That copy can survive the call.
  fn stages_reference(
    &self,
    graph: &InstructionGraph<'_>,
    dead: Registers,
    live: Registers,
  ) -> bool {
    if self.copied & live == Registers::EMPTY {
      return false;
    }
    matches!(
      graph.at(self.effect).map(|s| s.operation),
      Some(Operation::Call { callee, .. }) if callee > 0 && dead.contains(callee - 1)
    )
  }

  fn prepend(&mut self, graph: &InstructionGraph<'_>, pc: usize, step: &GraphInstruction<'_>) {
    let writes = step.fallthrough_writes();
    let untouched = writes.map_or(Registers::EMPTY, |writes| !(writes | step.flow.reads));
    self.concat_operands &= untouched;
    if let Operation::Load {
      value: RegisterValue::Concat { .. },
      ..
    } = step.operation
    {
      self.concat_operands |= step.flow.reads;
    }
    self.operands = (self.operands & untouched) | operands(graph, step);
    if let Some(writes) = writes.filter(|_| {
      matches!(
        step.operation,
        Operation::Clear { .. }
          | Operation::Load {
            value: RegisterValue::Boolean(_)
              | RegisterValue::Constant(_)
              | RegisterValue::Copy(_)
              | RegisterValue::Upvalue(_)
              | RegisterValue::Unary {
                operator: Unary::Not,
                ..
              },
            ..
          }
      )
    }) {
      self.overwritten |= writes;
      self.copied &= !writes;
      if let Operation::Load {
        destination,
        value: RegisterValue::Copy(source),
      } = step.operation
      {
        if destination > source {
          self.copied |= slot(source);
        }
      }
    } else {
      self.overwritten = Registers::EMPTY;
      self.copied = Registers::EMPTY;
      self.effect = pc;
    }
  }
}

// The compiler can stage literal operands in the same slots as
// earlier locals. Their consumption is part of the operation itself.
fn operands(graph: &InstructionGraph<'_>, step: &GraphInstruction<'_>) -> Registers {
  use Operation::*;
  let reads = step.flow.reads;
  match step.operation {
    Call { callee, .. } | TailCall { callee, .. } | ForPrepare(callee) => !Registers::below(callee),
    List(batch) => !Registers::below(batch.table + 1),
    Return(..)
    | Store(..)
    | Method { .. }
    | Load {
      value: RegisterValue::Concat { .. },
      ..
    } => reads,
    Load {
      destination,
      value: RegisterValue::Copy(source),
    } if destination < source => reads,
    Jump => step
      .flow
      .successors
      .iter()
      .flatten()
      .find_map(|&(next, _)| {
        let IteratorStep { base, .. } = graph.at(next)?.operation else {
          return None;
        };
        Some(range(base, base + 4))
      })
      .unwrap_or_default(),
    Test(crate::bytecode::Test::Truth { register, .. })
      if step.flow.successors.iter().flatten().all(|&(next, _)| {
        let Some(mut next) = graph.at(next) else {
          return false;
        };
        if matches!(next.operation, Jump) {
          let Some(target) = next.flow.successors[0].and_then(|(pc, _)| graph.at(pc)) else {
            return false;
          };
          next = target;
        }
        next.possible_writes().contains(register) && !next.flow.reads.contains(register)
      }) =>
    {
      reads
    }
    _ => Registers::EMPTY,
  }
}

// An overwrite on every path to the next callback hides the result
// of a NOT or constructor. All slots start observable, so a backward edge conservatively
// keeps references that the loop could expose on a later iteration.
fn observed_after(step: &GraphInstruction<'_>, observed: &[Registers]) -> Registers {
  step
    .flow
    .successors
    .iter()
    .flatten()
    .fold(Registers::EMPTY, |seen, &(next, written)| {
      seen | (observed.get(next).copied().unwrap_or(Registers::EMPTY) & !written)
    })
}

// A call keeps the caller's slots below its callee. Even a tail call
// to a native function can collect before the caller's frame is gone.
// Propagate the slots back to each test as reads. An intervening write
// hides the old reference only along the edge where it occurs.
fn guard_references(lift: &Lift<'_>, frames: &mut [crate::ir::ReferenceFrame]) {
  let visible = lift.graph.live_registers(|pc| {
    let step = lift.graph.at(pc)?;
    let mut flow = step.flow;
    flow.reads =
      if let Operation::Call { callee, .. } | Operation::TailCall { callee, .. } = step.operation {
        flow.successors = [None; 2];
        Registers::below(callee)
      } else {
        Registers::EMPTY
      };
    Some(flow)
  });
  for (pc, step) in lift.graph.iter() {
    if matches!(step.operation, Operation::Test(_)) {
      for (item, r) in frames[pc]
        .guard_references
        .iter_mut()
        .zip((step.flow.reads & visible[pc]).iter())
      {
        *item = Some(r as u8);
      }
    }
  }
}

// A stored literal can clear a reference before a lookup or reserve
// space above a prepared argument. Check how its test delivers a value
// so that an unrelated constant condition can still be simplified.
fn tested_literal_slot(lift: &Lift<'_>, pc: usize, step: &GraphInstruction<'_>) -> Option<usize> {
  let Operation::Test(crate::bytecode::Test::Truth {
    register,
    jump_on_truthy,
  }) = step.operation
  else {
    return None;
  };
  let load = pc.checked_sub(1)?;
  let boolean = lift
    .graph
    .lift(load)
    .ok()?
    .boolean_load(jump_on_truthy, false)
    == Some(register);
  let nil = !jump_on_truthy
    && matches!(lift.graph.at(load)?.operation, Operation::Clear { first, last } if first == register && first == last);
  if !(boolean || nil) || lift.has_external_entry(load, pc + 1) {
    return None;
  }
  let jump = lift.plain_jump_target(pc + 1)?;
  if jump < pc + 2 {
    return None;
  }
  if boolean && jump == pc + 2 {
    // Either edge reaches the last argument. A separate local would
    // force the callee into another slot before the arguments run.
    let prior = lift.graph.at(load.checked_sub(1)?)?.value_destination()?;
    return (prior + 1 == register
      && lift
        .fixed_argument_call(jump, lift.f.code.len(), register)
        .is_some())
    .then_some(register);
  }
  // A multi-instruction alternative can reuse the literal's
  // slot for its call or its own test. A separate binding would
  // push that setup higher, even if the alternative is skipped.
  if jump > pc + 3
    && lift.graph.value_destination(pc + 2) == Some(register)
    && (lift.graph.value_destination(jump - 1) == Some(register)
      || jump > pc + 4
        && matches!(lift.ins(jump - 2), Some((crate::bytecode::Op::Test, r, ..)) if r == register)
        && lift
          .plain_jump_target(jump - 1)
          .is_some_and(|exit| exit >= jump))
  {
    return Some(register);
  }
  // A nil test next to a boolean pair can belong to the end of
  // a negated guard, where the final literal must be recovered.
  if !boolean {
    return None;
  }
  // In (false and true) or value and its dual, the first jump
  // bypasses the other literal and reaches the final operand.
  if jump == pc + 5
    && lift
      .graph
      .lift(pc + 2)
      .ok()?
      .boolean_load(!jump_on_truthy, false)
      == Some(register)
    && matches!(lift.ins(pc + 3), Some((crate::bytecode::Op::Test, r, _, c, _)) if r == register && c == usize::from(!jump_on_truthy))
    && lift
      .plain_jump_target(pc + 4)
      .is_some_and(|exit| exit >= jump)
  {
    return Some(register);
  }
  // A guarded constant can select either load of the boolean pair
  // or carry its already materialized result past both.
  (jump - 2..=jump)
    .any(|at| {
      let load = |pc, truth: bool| lift.graph.lift(pc).ok()?.boolean_load(truth, !truth);
      load(at, false) == Some(register) && load(at + 1, true) == Some(register)
    })
    .then_some(register)
}

// With "v = x and true or false", removing the literal can leave the
// tested operand above v. With "v = not not v", removing either NOT
// can leave an older reference above v. Retain the original layout if
// an implicit callback can see that slot.
fn observed_boolean(
  lift: &Lift<'_>,
  pc: usize,
  step: &GraphInstruction<'_>,
  frame: &mut crate::ir::ReferenceFrame,
) -> bool {
  let previous = || pc.checked_sub(1).and_then(|p| lift.graph.at(p));
  let literal = |pc, truth: bool| lift.graph.lift(pc).ok()?.boolean_load(truth, !truth);
  if tested_literal_slot(lift, pc, step)
    .is_some_and(|slot| frame.observable_temporary() || frame.observes_slot(slot))
  {
    frame.tests_literal = true;
    return true;
  }
  if !frame.reaches_callback {
    return false;
  }
  match step.operation {
    // A constant true edge can jump over the only use of a local.
    // The skipped expression can reserve a slot even when the jump
    // leads straight to a literal pair or the final fallback.
    Operation::Jump if lift.f.compiler.may_jump_on_true_literal && frame.holds_temporary => {
      step.exit.jump().is_some_and(|jump| {
        jump > pc + 2
          && !matches!(
            previous().map(|p| p.operation),
            Some(Operation::Test(_) | Operation::TestSet(_))
          )
          && (matches!((literal(jump - 1, false), literal(jump,true)),
            (Some(a), Some(b)) if a == b)
            || lift.graph.value_destination(jump).is_some()
              && lift.ins(jump - 2).is_some_and(|i| i.0.is_test())
              && lift
                .plain_jump_target(jump - 1)
                .is_some_and(|exit| exit > jump))
      })
    }
    Operation::TestSet(test) => {
      let copy = test.copy;
      // The destination can be any lower local, including one
      // separated from the temporary by another live binding.
      frame.tests_literal = copy.source > copy.destination
        && frame.observes_slot(copy.source)
        && previous().is_some_and(|step| match step.operation {
          Operation::Load {
            destination,
            value: RegisterValue::Boolean(_),
          } => destination == copy.source,
          Operation::Clear { first, last } => first == copy.source && last == first,
          _ => false,
        });
      frame.tests_literal
    }
    Operation::Load {
      destination,
      value: RegisterValue::Unary {
        operator: Unary::Not,
        register,
      },
    } => {
      register == destination + 1
        && frame.observes_slot(register)
        && previous().is_some_and(|p| inverting(p) && p.possible_writes().contains(register))
    }
    Operation::Test(test) => {
      // Early Lua 5.1 compilers can jump directly to the false load.
      // The arm skipped by that jump can still reserve a slot.
      if frame.holds_temporary
        && lift.f.compiler.may_jump_on_true_literal
        && lift.plain_jump_target(pc + 1) == Some(pc + 3)
        && lift
          .plain_jump_target(pc + 2)
          .is_some_and(|jump| jump > pc + 3 && literal(jump, false).is_some())
      {
        return true;
      }
      let crate::bytecode::Test::Truth { register, .. } = test else {
        return false;
      };
      let Some((dst, _)) = crate::func::boolean::literal_boolean_tail(&lift.f.code, pc) else {
        return false;
      };
      // A test of a higher register leaves that value intact. A shared
      // false edge or a write just below the next slot instead proves
      // that a double negation would have to borrow that slot.
      dst < register
        || lift.f.compiler.may_jump_on_true_literal
          && frame.observes_slot(dst + 1)
          && (dst == register && pc > 0 && lift.plain_jump_target(pc - 1) == Some(pc + 3)
            || dst > register && previous().is_some_and(|p| p.possible_writes().contains(dst)))
    }
    _ => false,
  }
}

fn inverting(step: &GraphInstruction<'_>) -> bool {
  matches!(
    step.operation,
    Operation::Load {
      value: RegisterValue::Unary {
        operator: Unary::Not,
        ..
      },
      ..
    }
  )
}

// A comparison can consume a NOT or the result of two complementary
// boolean loads. Both spellings materialize a value before testing it.
fn compared_boolean(graph: &InstructionGraph<'_>, pc: usize, step: &GraphInstruction<'_>) -> bool {
  let boolean = inverting(step)
    || matches!(
      step.operation,
      Operation::Load {
        value: RegisterValue::Boolean(_),
        ..
      }
    ) && !literal(graph, pc, step);
  boolean
    && graph.at(step.end).is_some_and(|test| {
      matches!(
        test.operation,
        Operation::Test(crate::bytecode::Test::Compare { .. })
      ) && step.possible_writes() & test.flow.reads != Registers::EMPTY
    })
}

// These instructions can disappear with their last use, even though
// they overwrite a reference before a callback can observe it.
fn may_drop_write(lift: &Lift<'_>, step: &GraphInstruction<'_>) -> bool {
  let Operation::Load {
    destination,
    value: RegisterValue::Copy(source),
  } = step.operation
  else {
    // A discarded truth test of ... can still overwrite a temporary
    // exposed to the next lookup.
    return inverting(step)
      || matches!(step.operation, Operation::NewTable { .. })
      || matches!(step.operation, Operation::Vararg(values) if values.count == Arity::Fixed(1));
  };
  if !lift.live_at(step.end).contains(destination) {
    return true;
  }
  // A table may have weak values or redirect the store to __newindex.
  // Substituting the last read can remove the only strong reference.
  destination < source
    && lift.graph.at(step.end).is_some_and(|next| {
      matches!(next.operation, Operation::Store(store)
      if store.value() == Operand::Register(destination))
        && !lift.live_at(next.end).contains(destination)
    })
}

// Follow only paths that can still reach a callback after a write.
// At a join keep the lowest register that either path might change.
// A back edge can revisit any earlier assignment.
fn lowest_write_before_callback(
  pc: usize,
  step: &GraphInstruction<'_>,
  sites: &[Site],
) -> Option<u8> {
  let mut lowest = None;
  for &(next, writes) in step.flow.successors.iter().flatten() {
    if next <= pc {
      return Some(0);
    }
    if let Some(site) = sites.get(next).filter(|s| s.reaches_callback) {
      let here = writes.iter().next().map(|r| r as u8);
      lowest = [lowest, here, site.lowest_write]
        .into_iter()
        .flatten()
        .min();
    }
  }
  lowest
}

fn tested_writes(
  graph: &InstructionGraph<'_>,
  pc: usize,
  step: &GraphInstruction<'_>,
) -> Registers {
  pc.checked_sub(1)
    .and_then(|prev| graph.at(prev))
    .filter(|producer| may_invoke(producer.operation))
    .map_or(Registers::EMPTY, |producer| {
      producer.possible_writes() & step.flow.reads
    })
}

// A condition can leave a result above locals written on either arm.
// It has no more reads, but a later metamethod can still observe it.
// If one path uses the result, it is an operand of a value expression.
fn observed_test_slot(
  lift: &Lift<'_>,
  pc: usize,
  step: &GraphInstruction<'_>,
  observed: &[Registers],
) -> Option<usize> {
  if !matches!(step.operation, Operation::Test(_)) {
    return None;
  }
  let result = tested_writes(&lift.graph, pc, step) & observed_after(step, observed);
  if result == Registers::EMPTY {
    return None;
  }
  lift.dead_test_inputs(pc, result).iter().next()
}

// Follow the setup of the next call or tested operand on each path.
// Removing a lower binding can move a temporary into a slot that an
// intervening assignment overwrites before a callback.
fn reserved_before_operand(
  step: &GraphInstruction<'_>,
  sites: &[Site],
  observer_end: usize,
) -> usize {
  if step.end >= observer_end {
    return 0;
  }
  match step.operation {
    Operation::Call { callee, .. } if sites[step.end].reaches_callback => callee,
    Operation::Load { .. }
    | Operation::Clear { .. }
    | Operation::Method { .. }
    | Operation::NewTable { .. }
    | Operation::Test(_)
    | Operation::Store(_)
    | Operation::Vararg(_)
    | Operation::Jump => step
      .flow
      .successors
      .iter()
      .flatten()
      .filter_map(|&(pc, _)| sites.get(pc).map(|site| site.operand_base))
      .max()
      .unwrap_or(0),
    _ => 0,
  }
}

// A pair of complementary LOADBOOL instructions is a materialized
// comparison. Neither arm introduces an independent local.
fn literal(graph: &InstructionGraph<'_>, pc: usize, step: &GraphInstruction<'_>) -> bool {
  use RegisterValue::{Boolean, Constant};
  match step.operation {
    Operation::Clear { .. }
    | Operation::Load {
      value: Constant(_), ..
    } => true,
    Operation::Load {
      value: Boolean(_),
      destination,
    } => {
      let prior = pc.checked_sub(1).and_then(|p| graph.at(p));
      step.fallthrough_writes().is_some()
        && !prior.is_some_and(|prior| {
          matches!(prior.operation, Operation::Load { value: Boolean(_), destination: dst } if dst == destination)
            && prior.fallthrough_writes().is_none()
        })
    }
    _ => false,
  }
}

// A literal used only for its truth value can vanish together with
// the branch it decides. A later read still gives the binding a name.
fn last_test(lift: &Lift<'_>, pc: usize, slots: Registers) -> bool {
  let Some(test) = lift.graph.at(pc) else {
    return false;
  };
  matches!(
    test.operation,
    Operation::Test(crate::bytecode::Test::Truth { .. })
  ) && test.flow.reads & slots != Registers::EMPTY
    && test
      .flow
      .successors
      .iter()
      .flatten()
      .all(|&(next, _)| lift.live_at(next) & slots == Registers::EMPTY)
}

// At a short-circuit join a literal can replace the previous operand
// just before an arithmetic metamethod runs. When the operation consumes
// its last use above the result slot, lifting it into the expression
// would lose the separate write. Keep the frame on the first attempt.
fn last_operand(lift: &Lift<'_>, pc: usize, slots: Registers) -> bool {
  let Some(next) = lift.graph.at(pc) else {
    return false;
  };
  matches!(next.operation, Operation::Load {
    destination, value: RegisterValue::Arithmetic { .. },
  } if slots & Registers::below(destination + 1) == Registers::EMPTY)
    && next.flow.reads & slots != Registers::EMPTY
    && lift.live_at(next.end) & slots == Registers::EMPTY
}

// A literal followed by a test of that register has one reachable edge.
// Lua can thread the edge through a second jump.
fn literal_successor<'a, 'f>(
  lift: &'a Lift<'f>,
  literal: &GraphInstruction<'_>,
) -> Option<(usize, &'a GraphInstruction<'f>)> {
  use crate::bytecode::Test;
  use crate::func::Constant;
  let test = lift.graph.at(literal.end)?;
  let Operation::Test(Test::Truth {
    register,
    jump_on_truthy,
  }) = test.operation
  else {
    return None;
  };
  if !literal.possible_writes().contains(register) {
    return None;
  }
  let truth = match literal.operation {
    Operation::Clear { .. } => false,
    Operation::Load {
      value: RegisterValue::Boolean(value),
      ..
    } => value,
    Operation::Load {
      value: RegisterValue::Constant(i),
      ..
    } => !matches!(
      lift.f.constants.get(i)?,
      Constant::Nil | Constant::Bool(false)
    ),
    _ => return None,
  };
  let (jump, skip) = test.exit.branch()?;
  let mut next = lift
    .graph
    .at(if truth == jump_on_truthy { jump } else { skip })?;
  if let Operation::Jump = next.operation {
    next = lift.graph.at(next.exit.jump()?)?;
  }
  Some((register, next))
}

// A previous occupant is unobservable if the selected edge returns
// or writes the same slot before it can call user code.
fn observed_test(lift: &Lift<'_>, literal: &GraphInstruction<'_>) -> bool {
  let Some((register, next)) = literal_successor(lift, literal) else {
    return true;
  };
  !matches!(next.operation, Operation::Return(..))
    && (may_invoke(next.operation) || !next.possible_writes().contains(register))
}

impl Analyze<&Lift<'_>> for AnalyzeReleases {
  type Facts = ReleasePlan;
  fn analyze(&self, lift: &Lift<'_>) -> Self::Facts {
    let mut plan = ReleasePlan::default();
    let graph = &lift.graph;
    // A back edge through a possible callback extends the interval in
    // which a release can be observed, even past the last call in the code.
    let mut last = 0;
    let mut has_literal = false;
    let mut tested_operand = false;
    let mut has_guard = false;
    let mut has_call = false;
    let mut track_overwrites = false;
    let mut sites = vec![Site::default(); lift.f.code.len() + 1];
    let mut written = Registers::EMPTY;
    for (pc, step) in graph.iter() {
      has_call |= matches!(
        step.operation,
        Operation::Call { .. } | Operation::TailCall { .. }
      );
      // A literal jump can skip the only arm that sets the frame's
      // high point. Recover the arm before simplifying its condition.
      if let Operation::Test(_) = step.operation {
        has_guard = true;
        tested_operand = tested_operand || tested_writes(graph, pc, step) != Registers::EMPTY;
        if lift.skipped_test_frame(pc) {
          plan.preserve = true;
        }
      }
      if let Operation::Clear { first, .. } = step.operation {
        sites[pc].initial = written & !Registers::below(first) == Registers::EMPTY;
      }
      written |= step.possible_writes();
      has_literal |= literal(graph, pc, step);
      sites[pc].compared_boolean = compared_boolean(graph, pc, step);
      sites[pc].track_overwrite = may_drop_write(lift, step) || sites[pc].compared_boolean;
      track_overwrites |= sites[pc].track_overwrite;
      if may_invoke(step.operation) {
        last = pc;
        sites[pc].implicit_callback = implicit_callback(step.operation, self.has_closing_local);
        // Closing an ordinary captured local only detaches its upvalue.
        // A to-be-closed local can also invoke a metamethod.
        match step.operation {
          Operation::Call { .. } | Operation::TailCall { .. } => {}
          Operation::Close(_) if !self.has_closing_local => {}
          _ => plan.implicit_call_end = pc + 1,
        }
      }
      for &(next, _) in step.flow.successors.iter().flatten() {
        if next > step.end {
          if let Some(site) = sites.get_mut(next) {
            site.join = true;
          }
        } else if next <= last && next < pc {
          last = pc;
          if next < plan.implicit_call_end {
            plan.implicit_call_end = pc + 1;
          }
        }
      }
    }
    // Moving an initial call down also moves any references its
    // callee leaves behind, visible to a subsequent metamethod.
    // An observer on the other arm cannot see a callee's temporaries.
    // Keep a back edge conservative until its target has been visited.
    if plan.implicit_call_end != 0 {
      for (pc, step) in graph.iter().rev() {
        if pc < plan.implicit_call_end {
          sites[pc].reaches_callback = sites[pc].implicit_callback
            || step.flow.successors.iter().flatten().any(|&(next, _)| {
              next <= pc || sites.get(next).is_some_and(|site| site.reaches_callback)
            });
          if tested_operand && sites[pc].reaches_callback {
            sites[pc].lowest_write = lowest_write_before_callback(pc, step, &sites);
          }
          if let Operation::Call { callee, .. } = step.operation {
            if sites[pc].reaches_callback
              && lift.all_captures & !Registers::below(callee) != Registers::EMPTY
            {
              plan.observed_calls |= slot(callee);
            }
          }
        }
      }
      plan.preserve |= super::reservations::entry_call(lift)
        .is_some_and(|(_, end, _)| sites[end].reaches_callback);
    }
    plan.anchored = Registers::below(lift.f.incoming_registers()) & !(written | lift.all_captures);
    plan.tests.last_observer = last;
    if last == 0 {
      return plan;
    }
    // With implicit entry nils the first lookup or constructor can
    // already start above a local. A later callback can see the slot
    // it occupies even if the local's first value is unused.
    if lift.f.compiler.entry_nils == crate::dialect::EntryNils::Implicit {
      plan.preserve |= graph.at(0).is_some_and(|step| {
        let first = match step.operation {
          Operation::NewTable { target, .. } => Some(target),
          op => super::reservations::lookup_destination(op),
        };
        let incoming = lift.f.argument_slots();
        first.is_some_and(|dst| {
          dst > incoming
            && range(incoming, dst) & !lift.live_at(0) != Registers::EMPTY
            && sites[step.end].reaches_callback
            && !super::reservations::captured_initializer(lift, 0, dst, |p| {
              sites[p].reaches_callback
            })
        })
      });
    }
    let before = references(lift, plan.anchored, &sites);
    let top = usize::from(lift.f.signature.stack).saturating_sub(1);
    plan.reference_frames = before
      .iter()
      .zip(&sites)
      .map(|(state, site)| crate::ir::ReferenceFrame {
        reaches_callback: site.reaches_callback,
        observed: state.is_some_and(|r| r.observed),
        holds_temporary: state.is_some_and(|r| r.first_temporary <= top),
        exposes_temporary: site.reaches_callback
          && state.is_some_and(|r| r.first_temporary == top + 1),
        reserves_operand: false,
        tests_literal: false,
        requires_register: false,
        guard_references: [None; 2],
        top: match state {
          Some(r) if r.first_temporary <= top => lift.f.signature.stack,
          Some(r) => r
            .slots
            .iter()
            .last()
            .map_or(0, |r| (r as u8).saturating_add(1)),
          None => 0,
        },
      })
      .collect();
    for (pc, step) in graph
      .iter()
      .take_while(|(pc, _)| has_guard || *pc < plan.implicit_call_end)
    {
      let frame = &mut plan.reference_frames[pc];
      // SELF saves the receiver one slot above the callee before
      // __index runs. A dot call prepares that argument afterwards.
      // After substitution only the call base identifies the lookup,
      // so every lookup at that base must permit the earlier write.
      if let Operation::Load {
        destination,
        value: RegisterValue::Field { .. },
      } = step.operation
      {
        if usize::from(frame.top) > destination + 1 {
          plan.observed_receivers |= slot(destination);
        }
      }
      // A full RK window can force a register even after moving a
      // literal into SETTABLE. Preserve no separate local in that case.
      if lift.f.constant_pool().len() >= Operand::RK_LIMIT {
        frame.requires_register = match step.operation {
          Operation::Clear { .. } => !lift.prefers_staged_literal(step.end, None),
          Operation::Load {
            value: RegisterValue::Boolean(value),
            ..
          } => !lift.prefers_staged_literal(step.end, Some(value)),
          _ => false,
        };
      }
      plan.preserve |= observed_boolean(lift, pc, step, frame);
    }
    if has_guard && has_call {
      guard_references(lift, &mut plan.reference_frames);
    }
    plan.choice_frame = choice_frame(lift, &before, top, &sites);
    plan.preserve |= plan
      .choice_frame
      .and_then(|frame| frame.skipped_reservation())
      .is_some();

    // Dead locals after a lookup can still determine its frame size.
    // Shrinking the frame early can overwrite a temporary left by a
    // previous callee as the metamethod starts.
    let temporary_at_top = before[last].is_some_and(|r| r.first_temporary <= top);
    let closure_peak = lift.all_captures.contains(top) && temporary_at_top;
    let track_results = tested_operand && plan.implicit_call_end != 0;
    let entry = super::reservations::entry_operand(lift);
    if !(has_literal || track_overwrites || closure_peak || track_results || entry.is_some()) {
      return plan;
    }
    let late_peak = temporary_at_top
      && !graph
        .iter()
        .take_while(|(pc, _)| *pc <= last)
        .any(|(_, s)| (s.flow.reads | s.possible_writes()).contains(top));
    let mut observed = if track_overwrites || track_results {
      vec![Registers::ALL; lift.f.code.len()]
    } else {
      Vec::new()
    };
    let mut following = Following::default();
    for (pc, step) in graph.iter().rev() {
      if !observed.is_empty() && !may_invoke(step.operation) {
        observed[pc] = observed_after(step, &observed);
      }
      let mut base = reserved_before_operand(step, &sites, plan.implicit_call_end);
      if track_results && sites[pc].reaches_callback {
        if let Some(r) = observed_test_slot(lift, pc, step, &observed) {
          plan.tests.results.push(pc);
          // A direct lookup runs before its destination is overwritten.
          // Only an intervening lower write can destroy a shifted result.
          if sites[pc]
            .lowest_write
            .is_some_and(|dst| usize::from(dst) < r)
          {
            base = base.max(r);
          }
        }
      }
      if base > lift.f.argument_slots() {
        let writes = step.possible_writes();
        if (sites[pc].track_overwrite || literal(graph, pc, step))
          && writes.contains(base - 1)
          && !lift.live_at(step.end).contains(base - 1)
        {
          plan.reference_frames[pc].reserves_operand = true;
          plan.pending.push((pc, slot(base - 1)));
        }
        // A replacement can take over the declaration. Only a
        // preceding slot can still affect the size of this frame.
        sites[pc].operand_base = writes.iter().next().map_or(base, |first| first.min(base));
      }
      // Returning a closure that captures the highest local would
      // allocate it above that binding. The extra slot can keep a
      // previous callee's temporary alive during an earlier lookup.
      if closure_peak && step.flow.reads.contains(top) {
        if let Operation::Closure { target, .. } = step.operation {
          if target < top {
            plan.pending.push((pc, slot(target)));
          }
        }
      }
      // A final direct call consumes its own operands. It cannot
      // observe the higher slots left behind by moving this call down.
      // Keep tracking actual references in the overwritten slot.
      let final_call = following.effect == last
        && graph.at(last).is_some_and(|s| {
          matches!(
            s.operation,
            Operation::Call { .. } | Operation::TailCall { .. }
          )
        });
      if pc < last && sites[pc].track_overwrite {
        let refs = before[pc].unwrap_or(References::EMPTY);
        let visible = observed.get(step.end).copied().unwrap_or(Registers::EMPTY);
        let risk =
          step.possible_writes() & (refs.slots | !Registers::below(refs.first_temporary)) & visible;
        match step.operation {
          // At the join one of the final boolean loads may be unreachable.
          // Account for every path into the comparison, including jumps
          // past that load from an earlier NOT.
          _ if sites[pc].compared_boolean
            && sites[step.end].reaches_callback
            && before[step.end].is_some_and(|joined| {
              joined.first_temporary <= top
                || joined.slots & step.possible_writes() != Registers::EMPTY
            }) =>
          {
            plan.tests.writes.push(step.end);
          }
          Operation::Load {
            destination,
            value: RegisterValue::Copy(source),
          } => {
            let live = lift.live_at(step.end);
            // Even a fresh, unread copy can become the last reference
            // when a later store or closure replaces the argument.
            let saves_argument = source < lift.f.incoming_registers()
              && !plan.anchored.contains(source)
              && !live.contains(destination)
              && visible.contains(destination);
            plan.preserve |= saves_argument;
            if refs.slots.contains(destination)
              && (live.contains(destination)
                || destination < source && updates::reused_call_result(lift, pc, source))
            {
              // An assignment to the lower slot can survive substitution.
              // Check the write again after simplification.
              plan.pending.push((pc, slot(destination)));
            } else {
              // Removing the last use can extend the source binding.
              // Removing a frame reservation can expose a temporary
              // left by a callee, even above the return slots.
              let last_use = refs.slots.contains(source) && !live.contains(source);
              plan.preserve |= live.contains(destination)
                || risk != Registers::EMPTY
                || last_use
                // A discarded copy can move the next lookup down
                // into the callee slot and shrink the whole frame.
                || destination + 1 == refs.first_temporary && refs.first_temporary <= top && plan.choice_frame.is_some()
                || destination == top && temporary_at_top;
            }
          }
          Operation::NewTable { .. } => {
            let dead = step.possible_writes() & !lift.live_at(step.end);
            plan.preserve |= dead != Registers::EMPTY
              && (risk != Registers::EMPTY || !final_call && refs.first_temporary <= top);
          }
          _ if risk != Registers::EMPTY && last_test(lift, step.end, risk) => {
            plan.tests.writes.push(step.end);
          }
          _ => {}
        }
      }
      if ((late_peak && pc > last && literal(graph, pc, step))
        || before[pc].is_some_and(|r| r.observed)
          && matches!(
            step.operation,
            Operation::Load {
              value: RegisterValue::Copy(_),
              ..
            }
          )
          && plan
            .choice_frame
            .and_then(|f| f.last_reservation)
            .is_some_and(|end| end >= pc))
        && step.possible_writes() & !lift.live_at(step.end) != Registers::EMPTY
      {
        plan.preserve = true;
      }
      if pc < last && literal(graph, pc, step) {
        let References {
          slots: incoming,
          first_temporary,
          ..
        } = before[pc].unwrap_or(References::EMPTY);
        // A literal key can take no slot at all. Even joining just the
        // suffix of a concatenation can change the top of the frame.
        // A prior call can leave hidden references above its results.
        if let Operation::Load {
          destination,
          value: RegisterValue::Constant(i),
        } = step.operation
        {
          if following.concat_operands.contains(destination)
            && (first_temporary < lift.f.signature.stack as usize
              || incoming & !Registers::below(destination) != Registers::EMPTY)
            && lift
              .f
              .constants
              .get(i)
              .is_some_and(|k| k.as_string().is_some())
          {
            plan.strings.push(i);
          }
        }
        let live = lift.live_at(step.end);
        if following.effect < last
          && following.stages_reference(graph, step.possible_writes() & !live, incoming & live)
        {
          plan.preserve = true;
        }
        // A shifted operand frame can expose a higher slot. At a
        // branch boundary only the actual overwritten registers
        // identify the binding shared by both paths.
        let exposed = if sites[step.end].join
          || graph
            .at(step.end)
            .is_some_and(|s| matches!(s.operation, Operation::Jump))
        {
          incoming
        } else {
          // Even a slot below the first temporary can reserve space
          // for a condition. Inlining it into an initializer would shift
          // lookups and calls down, leaving a higher reference untouched.
          let temporary = if !final_call && first_temporary <= top {
            !live
          } else {
            !Registers::below(first_temporary) & !live
          };
          temporary | Registers::below(incoming.iter().last().map_or(0, |r| r + 1))
        };
        // A tested literal can disappear even if its only use reads it.
        // A lookup on the selected path can run user code before replacing
        // its destination. This also applies to a slot left by a callee.
        let replaced = step.possible_writes() & (incoming | !Registers::below(first_temporary));
        if replaced != Registers::EMPTY {
          // A comparison consumes a materialized value even if the value
          // itself came from a short circuit such as (a and false) == true.
          let compared = graph.at(step.end).is_some_and(|next| {
            matches!(
              next.operation,
              Operation::Test(crate::bytecode::Test::Compare { .. })
            ) && next.flow.reads & replaced != Registers::EMPTY
          });
          if compared || last_test(lift, step.end, replaced) && observed_test(lift, step) {
            plan.tests.writes.push(step.end);
          }
        }
        let risk =
          step.possible_writes() & exposed & !following.overwritten & !(following.operands & live);
        // A call can supply every new local directly. Moving it down
        // can still shrink the stack seen by an earlier metamethod.
        if risk != Registers::EMPTY
          && !(sites[pc].initial
            && !plan.reference_frames[pc].observed
            && assigned_results(graph, following.effect, risk))
        {
          if risk & !live != Registers::EMPTY
            && risk == step.possible_writes()
            && directly_replaced(graph, step.end, risk, first_temporary, incoming)
          {
            // No earlier reference in this slot. Only the replacement
            // needs to stay here, even when its lookup can run Lua.
            plan.pending.push((step.end, risk));
          } else if last_test(lift, step.end, risk)
            || risk & !live != Registers::EMPTY
            || sites[step.end].join && last_operand(lift, step.end, risk)
          {
            plan.preserve = true;
          } else {
            plan.pending.push((pc, risk));
          }
        }
      }
      following.prepend(graph, pc, step);
    }
    // A leading test of a parameter can skip the first temporary. Lua
    // 5.1 emits no initializer for the nil slots below that temporary.
    // Check the path through this particular load. An unrelated call
    // on a sibling path can have the same base.
    plan.entry_operand = entry.and_then(|(base, next, _)| {
      (sites[0].operand_base == base && sites[next].operand_base >= base).then_some(base)
    });
    plan.preserve |= plan.entry_operand.is_some();
    plan.pending.reverse();
    plan.strings.sort_unstable();
    plan.strings.dedup();
    plan.tests.writes.reverse();
    plan.tests.results.reverse();
    plan
  }
}
// A lookup or arithmetic instruction can overwrite the dead literal
// in place. Higher callee slots are unaffected if the replacement
// remains assigned to the same local in the simplified body.
fn directly_replaced(
  graph: &InstructionGraph<'_>,
  pc: usize,
  slots: Registers,
  first_temporary: usize,
  incoming: Registers,
) -> bool {
  let Some(next) = graph.at(pc) else {
    return false;
  };
  matches!(next.operation, Operation::Load {
    destination,
    value: RegisterValue::Field { .. } | RegisterValue::UpvalueField { .. }
      | RegisterValue::Global(_) | RegisterValue::Arithmetic { .. }
      | RegisterValue::Unary { .. }
  } if slots == slot(destination)
    && destination < first_temporary
    && incoming & !Registers::below(destination) == Registers::EMPTY
    && !next.flow.reads.contains(destination))
}

// Moving a call down into the cleared group writes its callee and
// arguments first. A direct call runs with the higher slots outside
// its active frame. Check the whole result copy before relying on it.
fn assigned_results(graph: &InstructionGraph<'_>, pc: usize, slots: Registers) -> bool {
  let Some(call) = graph.at(pc) else {
    return false;
  };
  let Operation::Call {
    callee,
    results: Arity::Fixed(n),
    ..
  } = call.operation
  else {
    return false;
  };
  if n == 0 || callee < n || slots != range(callee - n, callee) {
    return false;
  }
  let mut next = call.end;
  let mut pending = slots;
  for _ in 0..n {
    let Some(step) = graph.at(next) else {
      return false;
    };
    let Operation::Load {
      destination,
      value: RegisterValue::Copy(src),
    } = step.operation
    else {
      return false;
    };
    if !pending.contains(destination) || src != destination + n {
      return false;
    }
    pending &= !slot(destination);
    next = step.end;
  }
  true
}

fn may_invoke(op: Operation) -> bool {
  matches!(
    op,
    Operation::Call { .. }
      | Operation::TailCall { .. }
      | Operation::Method { .. }
      | Operation::IteratorStep { .. }
      | Operation::Close(_)
      | Operation::Store(..)
      | Operation::List(..)
      | Operation::Test(crate::bytecode::Test::Compare { .. })
      | Operation::Load {
        value: RegisterValue::Global(_)
          | RegisterValue::Field { .. }
          | RegisterValue::UpvalueField { .. }
          | RegisterValue::Arithmetic { .. }
          | RegisterValue::Concat { .. }
          | RegisterValue::Unary {
            operator: Unary::Minus | Unary::Length | Unary::BitNot,
            ..
          },
        ..
      }
  )
}
