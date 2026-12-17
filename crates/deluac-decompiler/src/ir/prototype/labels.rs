//! Choose where a structured lift needs an explicit control transfer.

use super::LabelPlan;
use crate::bytecode::{Arity, Op, Operation, WordOrigin};
use crate::dialect::GotoMode;
use crate::ir::write::copies_assignment;
use crate::ir::{Expr, Lift, LocalScopeEnd, Stmt};
use crate::registers::Registers;
use crate::structure::LoopRegion;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Return label sets in retry order. Even an empty set enables
/// unmarked transfers to the terminal label of an enclosing loop.
pub(super) fn candidates(
  lift: &Lift<'_>,
  structured: Option<&[Stmt]>,
  shared: bool,
  prefer_labels: bool,
) -> Vec<BTreeSet<usize>> {
  let uncaptured = lift.all_captures == Registers::EMPTY;
  if !prefer_labels && !shared {
    // For captured functions, retry a structured lift only if two
    // jumps could hide an arm with no incoming edges.
    let candidate = if uncaptured {
      lift.f.code.iter().any(|i| i.op == Op::Jmp)
    } else {
      lift
        .f
        .code
        .windows(2)
        .any(|pair| pair[0].op == Op::Jmp && pair[1].op == Op::Jmp)
    };
    if !candidate {
      return Vec::new();
    }
  }
  let ExplicitLabels {
    targets: mut labels,
    missed_transfer,
    requires_labels,
  } = explicit_labels(lift, structured);
  // A reserved forward jump can skip a whole block, including its
  // lexical CLOSE. Following just the reachable path loses that block.
  if shared && lift.f.compiler.gotos == GotoMode::ReservedClose {
    let before = labels.len();
    for (pc, _) in lift.graph.iter() {
      if lift.f.code[pc].origin == WordOrigin::ReservedClose
        && (pc == 0 || !lift.f.code[pc - 1].op.is_test())
      {
        labels.extend(lift.plain_jump_target(pc).filter(|&target| {
          target > pc + 1
            && matches!(lift.ins(target - 1), Some((Op::Close, ..)))
            && !lift.has_external_entry(pc, target)
        }));
      }
    }
    if !prefer_labels && labels.len() > before {
      return vec![labels];
    }
  }
  if prefer_labels {
    labels.extend(forward_labels(lift));
    return vec![labels];
  }
  // A structured lift can discard a skipped block or turn a goto into a latch.
  if requires_labels {
    return vec![labels];
  }
  let Some(body) = structured else {
    return vec![labels];
  };
  // A close without a captured binding or a new call frame at the
  // same base can rule out an otherwise complete structured lift.
  if uncaptured
    && (missed_transfer
      || reuses_call_results(lift, body)
      || shared && missing_else_jump(lift, body))
  {
    labels.extend(forward_labels(lift));
    return vec![labels];
  }
  if !shared || !(copies_assignment(body) || uncaptured && copies_test(body)) {
    return Vec::new();
  }
  // Shared tails can duplicate a write or a test. Try the explicit
  // targets first, then the ambiguous forward jumps. When captures
  // would need heap cells the solver must compare the alternatives.
  let mut plans = Vec::new();
  if lift.attempt.possible_cells == Registers::EMPTY {
    plans.push(labels.clone());
  }
  if uncaptured {
    labels.extend(forward_labels(lift));
    if plans.last() != Some(&labels) {
      plans.push(labels);
    }
  }
  plans
}

// A call with several results reserves consecutive local slots. A
// second initializer at the same base cannot belong to an else arm
// inside the first declaration's lifetime. The jump that skips it
// transfers control to a label outside the first scope.
fn reuses_call_results(lift: &Lift<'_>, body: &[Stmt]) -> bool {
  Stmt::any_in(body, |s| {
    let Stmt::If(test, _, no) = s else {
      return false;
    };
    let Some(Stmt::Set(next, _)) = no.first() else {
      return false;
    };
    let Some(pc) = test.last_test() else {
      return false;
    };
    let Some(Operation::Call {
      callee,
      results: Arity::Fixed(count),
      ..
    }) = pc
      .checked_sub(1)
      .and_then(|pc| lift.graph.lift(pc).ok())
      .map(|ins| ins.operation)
    else {
      return false;
    };
    if count < 2 || !test.expr.reads().contains(callee) {
      return false;
    }
    let Some(start) = lift.plain_jump_target(pc + 1) else {
      return false;
    };
    if start == 0
      || lift.plain_jump_target(start - 1).is_none()
      || !next.range().is_some_and(|r| r.start == start)
    {
      return false;
    }
    let results = callee..callee + count;
    if !next
      .iter()
      .any(|dest| matches!(dest, Expr::Reg(r) if results.contains(r)))
    {
      return false;
    }
    for stmt in no {
      let Stmt::Set(to, rhs) = stmt else {
        break;
      };
      if to.len() > 1 && matches!(rhs.as_slice(), [Expr::Call(_, _, base)] if *base == callee) {
        return true;
      }
    }
    false
  })
}

// An else needs a jump over its body even when the then arm returns.
// A back edge followed by a jump over the latch is another distinct
// pair of transfers, a continuation and a break.
fn missing_else_jump(lift: &Lift<'_>, body: &[Stmt]) -> bool {
  Stmt::any_in(body, |stmt| {
    let Stmt::If(test, _, no) = stmt else {
      return false;
    };
    if no.is_empty() {
      return false;
    }
    let Some(before) = test
      .last_test()
      .and_then(|pc| lift.plain_jump_target(pc + 1))
      .and_then(|jump| jump.checked_sub(1))
    else {
      return false;
    };
    matches!(lift.ins(before), Some((Op::Return | Op::TailCall, ..)))
      || before > 0
        && lift
          .unconditional_back_edge(before - 1)
          .is_some_and(|head| {
            lift.plain_jump_target(before).is_some_and(|exit| {
              exit > before + 1 && lift.unconditional_back_edge(exit - 1) == Some(head)
            })
          })
  })
}

fn copies_test(body: &[Stmt]) -> bool {
  let mut seen = HashSet::new();
  Stmt::any_in(body, |stmt| match stmt {
    Stmt::If(test, ..) => test.last_test().is_some_and(|pc| !seen.insert(pc)),
    Stmt::ElseIf(arms, _) => arms
      .iter()
      .any(|(test, _)| test.last_test().is_some_and(|pc| !seen.insert(pc))),
    _ => false,
  })
}

// A shared destination and crossing edges (a < b < target(a) < target(b))
// can force a structured lift to duplicate a tail. Look for a standalone
// jump among the predecessors. A reserved CLOSE identifies an explicit
// transfer even if the other incoming edges are nested.
fn forward_labels(lift: &Lift<'_>) -> BTreeSet<usize> {
  #[derive(Default)]
  struct Incoming {
    count: usize,
    standalone: bool,
    crossing_or_marked: bool,
    skips_shared_entry: bool,
  }
  let mut incoming = BTreeMap::<usize, Incoming>::new();
  for (pc, _) in lift.graph.iter() {
    let Some(target) = lift.plain_jump_target(pc) else {
      continue;
    };
    if target <= pc + 1 || target >= lift.f.code.len() {
      continue;
    }
    let marked = lift.f.code[pc].origin == WordOrigin::ReservedClose;
    let crossing = incoming.range(pc + 1..target).next().is_some();
    // A single conditional goto can jump over a shared fallthrough
    // block. Count the incoming edges before adding this one, since
    // the skipped block may also be the join of a short-circuit test.
    let over_shared_entry = incoming
      .get(&(pc + 1))
      .is_some_and(|incoming| incoming.count > 1);
    let edges = incoming.entry(target).or_default();
    edges.count += 1;
    edges.standalone |= pc > 0
      && !lift.f.code[pc - 1].op.is_test()
      && (marked
        || lift.f.code[pc - 1].op != Op::Jmp
        || lift.plain_jump_target(pc - 1) == Some(pc + 1));
    edges.crossing_or_marked |= marked || crossing;
    edges.skips_shared_entry |= pc > 0
      && (lift.f.code[pc - 1].op.is_test() || lift.plain_jump_target(pc - 1) == Some(pc + 1))
      && over_shared_entry;
  }
  incoming.retain(|target, edges| {
    ((edges.count > 1 && edges.standalone && edges.crossing_or_marked)
      || (edges.count == 1 && edges.skips_shared_entry))
      && !matches!(
        lift.ins(*target),
        Some((Op::ForLoop | Op::TForLoop | Op::TForCall | Op::Close, ..))
      )
  });
  incoming.into_keys().collect()
}

// A test normally owns the jump immediately after it. Lua 5.2 and 5.3
// can instead use that jump to reach a label after a return.
pub(super) fn standalone_transfers(lift: &Lift<'_>, simple: &LabelPlan) -> (LabelPlan, bool) {
  let mut incoming = vec![false; lift.f.code.len()];
  for (_, step) in lift.graph.iter() {
    for (next, _) in step.flow.successors.into_iter().flatten() {
      if let Some(edge) = incoming.get_mut(next) {
        *edge = true;
      }
    }
  }
  let mut targets = simple.targets.clone();
  let mut skipped = BTreeSet::new();
  let mut entries = BTreeMap::new();
  let mut transfers = BTreeMap::new();
  let mut preserve_order = false;
  let mode = lift.f.compiler.gotos;
  let after_return =
    |target: usize| target > 0 && matches!(lift.ins(target - 1), Some((Op::Return, ..)));
  for (pc, step) in lift.graph.iter() {
    if !matches!(step.operation, Operation::Jump) {
      continue;
    }
    let Some(target) = lift.plain_jump_target(pc) else {
      continue;
    };
    if pc > 0 && lift.f.code[pc - 1].op.is_test() {
      if mode == GotoMode::DirectBranch && after_return(target) {
        targets.insert(target);
      }
      continue;
    }
    targets.insert(target);
    if target <= pc {
      continue;
    }
    if target == pc + 1 {
      // Both encodings still emit a transfer even with no displacement.
      preserve_order |= matches!(
        lift.f.code[pc].origin,
        WordOrigin::ReservedClose | WordOrigin::ClosingJump { shared: true }
      );
      continue;
    }
    let previous = pc.checked_sub(1).and_then(|at| lift.plain_jump_target(at));
    if previous == Some(pc + 1) {
      entries.insert(target, pc);
    }
    // A backward goto can be threaded through a skipped goto to a
    // forward label. In 5.4 its CLOSE must precede the jump. A forward
    // goto in source would move the CLOSE to the destination.
    if lift.transfer_close(pc).is_some() && matches!(lift.ins(pc + 1), Some((Op::Close, ..))) {
      if let Some(&entry) = entries.get(&target) {
        if mode == GotoMode::SeparateJump {
          targets.insert(entry);
          transfers.insert(pc, entry);
        }
        preserve_order |= target == pc + 2;
      }
    }
    // A jump threading through the latch can skip both a declaration
    // and another transfer to the same exit. Keep both in source order.
    preserve_order |= skipped.contains(&target)
      && lift
        .plain_jump_target(target - 1)
        .is_some_and(|to| to <= target);
    if incoming.get(pc + 1) == Some(&false)
      && !matches!(
        lift.ins(pc + 1),
        Some((Op::LoadBool | Op::Jmp | Op::Close, ..))
      )
    {
      skipped.insert(target);
      // The dead part of an arm may follow the goto or, in direct
      // branches, the jump that skips it on the failed test.
      preserve_order |=
        after_return(target) || previous.is_some_and(|to| to > target && after_return(to));
    }
  }
  (
    LabelPlan {
      targets,
      transfers: Some(transfers),
    },
    preserve_order,
  )
}

struct ExplicitLabels {
  targets: BTreeSet<usize>,
  missed_transfer: bool,
  requires_labels: bool,
}

fn explicit_labels(lift: &Lift<'_>, body: Option<&[Stmt]>) -> ExplicitLabels {
  let mut requires_labels = false;
  let mut marked = BTreeSet::new();
  let mut labels = lift
    .loop_regions
    .values()
    .flatten()
    .filter_map(|region| match region {
      LoopRegion::Iterator(region) => region.external_label,
      _ => None,
    })
    .collect::<BTreeSet<_>>();
  for (pc, instruction) in lift.graph.iter() {
    if matches!(instruction.operation, Operation::Jump) {
      // A conditional exit can branch to the CLOSE immediately
      // preceding a return. Keep the fallthrough's nested closes on
      // the other side of the label, including after a backward goto.
      let closing_guard = match lift.f.compiler.gotos {
        GotoMode::DirectBranch => matches!(
          lift.f.code[pc].origin,
          WordOrigin::ClosingJump { shared: true }
        ),
        GotoMode::SeparateJump => {
          pc >= 2
            && lift.f.code[pc - 2].op.is_test()
            && lift.plain_jump_target(pc - 1) == Some(pc + 1)
        }
        _ => false,
      };
      if closing_guard {
        if let Some(exit) = lift.plain_jump_target(pc).filter(|&exit| {
          exit > pc + 1
            && matches!(lift.ins(exit), Some((Op::Close, ..)))
            && matches!(lift.ins(exit + 1), Some((Op::Return, ..)))
        }) {
          labels.insert(exit);
        }
      }
      if let Some((entry, exit)) = lift.skipped_arm(pc) {
        labels.insert(entry);
        if lift.f.compiler.gotos == GotoMode::DirectBranch {
          labels.insert(exit);
        }
        requires_labels = true;
      }
    }
    // A test skipping only CLOSE and JMP can select an early exit
    // to a return. Lua 5.5 uses a real close in place of the reserved
    // word when the goto leaves captured locals behind.
    if lift.f.compiler.gotos == GotoMode::ReservedClose
      && matches!(instruction.operation, Operation::Close(_))
      && pc >= 2
      && lift.f.code[pc - 2].op.is_test()
      && lift.plain_jump_target(pc - 1) == Some(pc + 2)
    {
      if let Some(exit) = lift
        .plain_jump_target(pc + 1)
        .filter(|&exit| exit > pc + 1 && matches!(lift.ins(exit), Some((Op::Return, ..))))
      {
        labels.insert(exit);
      }
    }
    // A backward goto can leave locals that belong to the current arm.
    // Its close or a jump over the following else arm distinguishes the
    // transfer from an ordinary loop latch.
    let Some(target) = lift.unconditional_back_edge(pc) else {
      continue;
    };
    // An earlier jump to a while header can name the label at the
    // foot of the body. Let the loop provide it, keeping its latch.
    if lift
      .loop_headers()
      .get(&target)
      .is_some_and(|&latch| pc < latch && lift.unconditional_back_edge(latch) == Some(target))
    {
      continue;
    }
    // A backward goto with its own closing word is a separate arm.
    // Replacing it with a latch would keep the arm's locals alive at
    // the loop header. A real loop can also close captures on restart.
    let reserved = lift.f.code[pc].origin == WordOrigin::ReservedClose;
    let closes_locals = lift.f.compiler.gotos == GotoMode::SeparateJump
      && lift
        .transfer_close(pc)
        .is_some_and(|base| lift.captured_at(pc - 1) & !Registers::below(base) == Registers::EMPTY);
    let start = pc - usize::from(closes_locals);
    if (reserved || closes_locals)
      && start >= 2
      && lift.f.code[start - 2].op.is_test()
      && lift.plain_jump_target(start - 1) == Some(pc + 1)
    {
      labels.insert(target);
      requires_labels = true;
      continue;
    }
    // A structured loop can close locals when it restarts. An unrelated
    // goto elsewhere in the function must not turn that latch into a
    // label and move its captures outside the iteration.
    if lift.transfer_close(pc).is_some()
      && lift.loop_regions.get(&target).is_some_and(|regions| {
        regions.iter().any(|region| match region {
          LoopRegion::Repeat(r) => {
            matches!(r.exit, crate::structure::RepeatExit::Close { latch, .. } if latch == pc)
          }
          LoopRegion::While(r) => r.latch == pc,
          _ => false,
        })
      })
    {
      continue;
    }
    if reserved || lift.transfer_close(pc).is_some() {
      marked.insert(target);
    }
    if pc > 0 && matches!(lift.ins(pc - 1), Some((Op::Close, ..)))
      || reserved
      || lift
        .plain_jump_target(pc + 1)
        .is_some_and(|next| next > pc + 1)
    {
      labels.insert(target);
    }
  }
  if let Some(graph) = &lift.blocks {
    for [first, second, exit] in graph.reordered_jumps() {
      labels.extend([first, second, exit]);
      marked.insert(second);
    }
  }
  // An existing loop label may already express the transfer. A
  // second label here would shorten the life of unrelated locals.
  if let Some(body) = body.filter(|_| !marked.is_empty()) {
    Stmt::any_in(body, |stmt| {
      if let Stmt::Label(target) = stmt {
        marked.remove(target);
      }
      marked.is_empty()
    });
  }
  ExplicitLabels {
    targets: labels,
    missed_transfer: !marked.is_empty(),
    requires_labels,
  }
}

// A candidate can mark a jump which the structured body already
// represents as a break. Only explicit transfers still need labels.
pub(super) fn jump_targets(body: &[Stmt]) -> HashSet<usize> {
  let mut targets = HashSet::new();
  Stmt::visit(body, |stmt| {
    if let Stmt::Goto { label, .. } = stmt {
      targets.insert(*label);
    }
  });
  targets
}

// A shared tail can put a label inside a sibling branch, or omit
// its block entirely. Validate forward and backward gotos against
// declarations in the current block and its enclosing blocks only.
pub(super) fn resolved(body: &[Stmt]) -> bool {
  fn block(
    setup: &[Stmt],
    body: &[Stmt],
    terminal: Option<usize>,
    visible: &mut HashSet<usize>,
  ) -> bool {
    let statements = || setup.iter().chain(body);
    let declarations = || {
      terminal
        .into_iter()
        .chain(statements().filter_map(|stmt| match stmt {
          Stmt::Label(pc) => Some(*pc),
          _ => None,
        }))
    };
    if !declarations().all(|pc| visible.insert(pc)) {
      return false;
    }
    let valid = statements().all(|stmt| match stmt {
      Stmt::Goto { label, .. } => visible.contains(label),
      Stmt::Locals(_, b, LocalScopeEnd::Label(pc)) => block(&[], b, Some(*pc), visible),
      Stmt::Locals(_, b, _) | Stmt::Repeat(b, ..) => block(&[], b, None, visible),
      Stmt::For(_, _, b, scope) | Stmt::Each(_, _, _, b, scope) => {
        block(&[], b, scope.label, visible)
      }
      Stmt::While(setup, _, b, _) => block(setup, b, None, visible),
      Stmt::If(_, a, b) => block(&[], a, None, visible) && block(&[], b, None, visible),
      Stmt::ElseIf(arms, tail) => {
        arms.iter().all(|(_, b)| block(&[], b, None, visible)) && block(&[], tail, None, visible)
      }
      _ => true,
    });
    for pc in declarations() {
      visible.remove(&pc);
    }
    valid
  }
  block(&[], body, None, &mut HashSet::new())
}

#[test]
fn jumps_can_see_enclosing_labels_but_not_sibling_labels() {
  use crate::ir::JumpSite;

  let jump = || Stmt::Goto {
    label: 2,
    live: Registers::EMPTY,
    site: JumpSite { pc: 0, scope: None },
  };
  let scope = |s| Stmt::locals(Registers::EMPTY, vec![s]);
  assert!(resolved(&[scope(jump()), Stmt::Label(2)]));
  assert!(resolved(&[Stmt::Label(2), scope(jump())]));
  assert!(!resolved(&[scope(Stmt::Label(2)), scope(jump())]));
  assert!(!resolved(&[jump(), scope(Stmt::Label(2))]));
  assert!(!resolved(&[Stmt::Label(2), Stmt::Label(2)]));
}
