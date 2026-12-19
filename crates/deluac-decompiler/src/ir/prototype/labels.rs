//! Choose where a structured lift needs an explicit control transfer.

use super::LabelPlan;
use crate::bytecode::{Arity, Op, Operation, WordOrigin};
use crate::dialect::GotoMode;
use crate::ir::write::copies_assignment;
use crate::ir::{Expr, Lift, LocalScopeEnd, Stmt};
use crate::registers::{range, slot, Registers};
use crate::structure::LoopRegion;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

// An ordinary break closes the loop body on its way out. The
// failed header skips that CLOSE. If it lands on CLOSE too, a
// transfer in the body named a label outside the loop.
fn missing_while_exits(lift: &Lift<'_>, body: Option<&[Stmt]>) -> BTreeSet<usize> {
  let mut targets = BTreeSet::new();
  if lift.f.compiler.gotos != GotoMode::SeparateJump || lift.all_captures == Registers::EMPTY {
    return targets;
  }
  for region in lift.loop_regions.values().flatten() {
    let LoopRegion::While(region) = region else {
      continue;
    };
    let exit = region.break_target();
    if region.continuation == exit
      && matches!(lift.ins(exit), Some((Op::Close, ..)))
      && (region.body..region.latch).any(|pc| lift.plain_jump_target(pc) == Some(exit))
    {
      targets.insert(exit);
    }
  }
  // A surrounding block may own the label and the following close.
  // Relabeling it here would discard the block's scope boundary.
  if let Some(body) = body.filter(|_| !targets.is_empty()) {
    for target in jump_targets(body) {
      targets.remove(&target);
    }
  }
  targets
}

/// Return label sets in retry order. Even an empty set enables
/// unmarked transfers to the terminal label of an enclosing loop.
pub(super) fn candidates(
  lift: &Lift<'_>,
  structured: Option<&[Stmt]>,
  shared: bool,
  prefer_labels: bool,
) -> Vec<BTreeSet<usize>> {
  let uncaptured = lift.all_captures == Registers::EMPTY;
  let closing_exits = missing_while_exits(lift, structured);
  if !prefer_labels && !shared && closing_exits.is_empty() {
    // Two jumps can hide an arm with no incoming edges. Lua 5.4
    // may emit adjacent lexical and landing closes. Lua 5.5 can
    // close on the way out, just before the jump.
    let candidate = if uncaptured {
      lift.f.code.iter().any(|i| i.op == Op::Jmp)
    } else {
      lift
        .f
        .code
        .windows(2)
        .any(|pair| match (pair[0].op, pair[1].op) {
          (Op::Jmp, Op::Jmp) => true,
          (Op::Close, Op::Close) => lift.f.compiler.gotos == GotoMode::SeparateJump,
          (Op::Close, Op::Jmp) => lift.f.compiler.gotos == GotoMode::ReservedClose,
          _ => false,
        })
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
  if requires_labels || !closing_exits.is_empty() {
    labels.extend(closing_exits);
    return vec![labels];
  }
  let Some(body) = structured else {
    // A jump out of the inner loop can share its target with a
    // second guard. Try their common label before giving every
    // jump over an else arm a label of its own.
    if lift.f.compiler.gotos.can_omit_close() && !lift.loop_regions.is_empty() {
      let mut shared = labels.clone();
      shared.extend(forward_labels(lift));
      if shared != labels {
        return vec![labels, shared];
      }
    }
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

// An ordinary fallthrough into 'until' does not need a label.
// Recover it when an exit immediately follows the jump to the test.
fn repeat_test_label(lift: &Lift<'_>, pc: usize) -> Option<usize> {
  let exit = lift.exit_after_skip(pc)?;
  let test = lift.transfer_target(pc)?;
  if test <= pc + 1 || test >= exit || !lift.ins(test)?.0.is_test() {
    return None;
  }
  let head = lift.plain_jump_target(test + 1)?;
  (head < pc && lift.loop_headers().get(&head) == Some(&(test + 1))).then_some(test)
}

// In Lua 5.4 two gotos can leave the same block before and after a
// declaration. The second skips the lexical CLOSE to land on the
// label's CLOSE. Keep the entire skipped block between the gotos.
fn skipped_block_label(lift: &Lift<'_>, pc: usize) -> Option<usize> {
  if lift.f.compiler.gotos != GotoMode::SeparateJump || (pc > 0 && lift.f.code[pc - 1].op.is_test())
  {
    return None;
  }
  let target = lift.plain_jump_target(pc)?;
  (target > pc + 2
    && matches!(lift.ins(target), Some((Op::Close, ..)))
    && matches!(lift.ins(target - 1), Some((Op::Close, ..)))
    && lift.plain_jump_target(target - 2) == Some(target)
    && !lift.has_external_entry(pc, target))
  .then_some(target)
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
      if let Some(target) = skipped_block_label(lift, pc) {
        labels.insert(target);
        requires_labels = true;
      }
      if let Some(test) = repeat_test_label(lift, pc) {
        labels.insert(test);
        requires_labels = true;
      }
      if let Some(target) = lift.terminal_goto(pc) {
        labels.insert(target);
        requires_labels = true;
        // A guarded goto can skip this close and jump to the
        // repeat test. Both destinations must then be in scope.
        if pc >= 2 && lift.f.code[pc - 2].origin == WordOrigin::ReservedClose {
          labels.extend(
            lift
              .plain_jump_target(pc - 2)
              .filter(|&to| to > pc && to < target),
          );
        }
      }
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
      if closing_guard || lift.threaded_exit_test(pc).is_some() {
        if let Some(exit) = lift.plain_jump_target(pc).filter(|&to| to > pc + 1) {
          let closes = matches!(lift.ins(exit), Some((Op::Close, ..)));
          let next = exit + usize::from(closes);
          // Lua 5.4 would branch directly to a break. Its separate
          // jump to the implicit return needs an explicit goto.
          // Outside the loop, an empty then arm has the same two
          // jumps. Leave it structured unless a CLOSE distinguishes it.
          if lift.f.compiler.gotos == GotoMode::SeparateJump
            && (closes || lift.exits_loop(pc, exit))
            && next + 1 == lift.f.code.len()
            && matches!(lift.ins(next), Some((Op::Return, _, 1, ..)))
          {
            labels.insert(exit);
            requires_labels = true;
          } else if closes && matches!(lift.ins(next), Some((Op::Return, ..))) {
            labels.insert(exit);
          }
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

// A label at the entry of a recognized loop suppresses its structured
// lowering. Prefer the actual loop while resolving transfers out of it,
// so each iteration still owns its captured locals.
pub(super) fn keep_loops(lift: &Lift<'_>, expanded: &LabelPlan) -> Option<LabelPlan> {
  let mut targets = expanded.targets.clone();
  targets.retain(|pc| {
    !lift.loop_regions.contains_key(pc)
      && lift.retained_while_latch(*pc, lift.f.code.len()).is_none()
  });
  if targets.len() == expanded.targets.len() {
    return None;
  }
  Some(LabelPlan {
    targets,
    transfers: expanded.transfers.clone(),
  })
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
// its block entirely. Before local recovery only lexical visibility
// is known. Afterwards a forward jump must also respect declarations.
pub(super) fn resolved(body: &[Stmt]) -> bool {
  valid_bindings(body, Registers::ALL)
}

fn valid_bindings(body: &[Stmt], bound: Registers) -> bool {
  LabelScopes::default().block(&[], body, None, bound, false)
}

// A call at the base of its result group starts a fresh frame. Even
// when a previous temporary used the same slot, the declaration plan
// may start a new local here. An enclosing binding stays in scope.
fn initializer(stmt: &Stmt, outer: Registers, seen: Registers) -> Option<(Registers, Registers)> {
  let slots = stmt.local_initializer()?;
  let existing = if stmt.call_initializer().is_some() {
    outer
  } else {
    seen
  };
  Some((slots, slots & !existing))
}

fn skipped_block(
  body: &[Stmt],
  bound: Registers,
  seen: Registers,
  jumps: &HashMap<usize, Registers>,
) -> Option<(usize, Registers)> {
  if jumps.is_empty() {
    return None;
  }
  let (slots, fresh) = initializer(&body[0], bound, seen)?;
  if slots != fresh {
    return None;
  }
  let end=body.iter().position(|stmt| {
    matches!(stmt, Stmt::Label(pc) if jumps.get(pc).is_some_and(|live| *live & slots == Registers::EMPTY))
  })?;
  body[end..]
    .iter()
    .all(|s| s.free_registers() & slots == Registers::EMPTY)
    .then_some((end, slots))
}

// A branch may skip a complete lexical block. Make that boundary
// explicit before discarding an otherwise faithful lift. Keep labels
// before the first declaration outside the block for other incoming edges.
pub(super) fn scope_skipped_locals(body: &mut Vec<Stmt>, bound: Registers) -> bool {
  if valid_bindings(body, bound) {
    return true;
  }
  let mut seen = bound;
  let mut jumps = HashMap::<usize, Registers>::new();
  let mut i = 0;
  while i < body.len() {
    if let Some((length, slots)) = skipped_block(&body[i..], bound, seen, &jumps) {
      let inner = body.drain(i..i + length).collect();
      body.insert(i, Stmt::Locals(slots, inner, LocalScopeEnd::Explicit));
    }
    Stmt::visit(std::slice::from_ref(&body[i]), |stmt| {
      if let Stmt::Goto { label, live, .. } = stmt {
        *jumps.entry(*label).or_default() |= *live;
      }
    });
    seen |= body[i].free_registers();
    i += 1;
  }
  valid_bindings(body, bound)
}

// Record the first jump to each visible label in declaration order.
// Only declarations in the label's own block can prevent entry.
// A jump inside a nested block may leave that block freely.
#[derive(Default)]
struct LabelScopes {
  first_jump: HashMap<usize, usize>,
  declarations: usize,
}

impl LabelScopes {
  fn block(
    &mut self,
    setup: &[Stmt],
    body: &[Stmt],
    terminal: Option<usize>,
    mut bound: Registers,
    repeat: bool,
  ) -> bool {
    let statements = || setup.iter().chain(body);
    let labels = || {
      terminal
        .into_iter()
        .chain(statements().filter_map(|stmt| match stmt {
          Stmt::Label(pc) => Some(*pc),
          _ => None,
        }))
    };
    if !labels().all(|pc| self.first_jump.insert(pc, usize::MAX).is_none()) {
      return false;
    }
    // Trailing labels are outside the locals' scope except in a
    // repeat loop, where the until condition still follows them.
    let tail = if repeat {
      usize::MAX
    } else {
      setup.len()
        + body
          .iter()
          .rposition(|s| !matches!(s, Stmt::Label(_) | Stmt::Empty))
          .map_or(0, |i| i + 1)
    };
    let outer = bound;
    let mut last = 0;
    let valid = statements().enumerate().all(|(i, stmt)| {
      let valid = match stmt {
        Stmt::Goto { label, .. } => {
          let Some(first) = self.first_jump.get_mut(label) else {
            return false;
          };
          *first = (*first).min(self.declarations);
          true
        }
        Stmt::Label(pc) => i >= tail || self.first_jump[pc] >= last,
        Stmt::Locals(slots, b, end) => {
          let label = match end {
            LocalScopeEnd::Label(pc) => Some(*pc),
            _ => None,
          };
          self.block(&[], b, label, bound | *slots, false)
        }
        Stmt::Repeat(b, ..) => self.block(&[], b, None, bound, true),
        Stmt::For(i, _, b, scope) => self.block(&[], b, scope.label, bound | slot(*i), false),
        Stmt::Each(i, n, _, b, scope) => {
          self.block(&[], b, scope.label, bound | range(*i, *i + *n), false)
        }
        Stmt::While(setup, _, b, _) => self.block(setup, b, None, bound, false),
        Stmt::If(_, a, b) => {
          self.block(&[], a, None, bound, false) && self.block(&[], b, None, bound, false)
        }
        Stmt::ElseIf(arms, tail) => {
          arms
            .iter()
            .all(|(_, b)| self.block(&[], b, None, bound, false))
            && self.block(&[], tail, None, bound, false)
        }
        _ => true,
      };
      if bound != Registers::ALL {
        if initializer(stmt, outer, bound).is_some_and(|(_, fresh)| fresh != Registers::EMPTY) {
          self.declarations += 1;
          last = self.declarations;
        }
        bound |= stmt.free_registers();
      }
      valid
    });
    for pc in labels() {
      self.first_jump.remove(&pc);
    }
    valid
  }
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

#[test]
fn a_jump_may_leave_locals_but_cannot_enter_their_scope() {
  use crate::ir::{Condition, JumpSite};

  let jump = || Stmt::Goto {
    label: 2,
    live: Registers::EMPTY,
    site: JumpSite { pc: 0, scope: None },
  };
  let init = || Stmt::assign(vec![Expr::Reg(0)], vec![Expr::Nil]);
  let inner = || Stmt::locals(slot(1), vec![jump()]);
  let body = [inner(), init(), Stmt::Label(2), Stmt::Break];
  assert!(resolved(&body));
  assert!(!valid_bindings(&body, Registers::EMPTY));
  assert!(valid_bindings(&body, slot(0)));
  assert!(valid_bindings(
    &[init(), inner(), Stmt::Label(2), Stmt::Break],
    Registers::EMPTY
  ));
  assert!(valid_bindings(
    &[inner(), init(), Stmt::Label(2), Stmt::Label(3)],
    Registers::EMPTY
  ));
  let repeat = Stmt::Repeat(
    vec![inner(), init(), Stmt::Label(2)],
    Condition::synthetic(Expr::Bool(true)),
    None,
    None,
  );
  assert!(!valid_bindings(&[repeat], Registers::EMPTY));

  let mut skipped = vec![jump(), init(), Stmt::Label(2), Stmt::Break];
  assert!(scope_skipped_locals(&mut skipped, Registers::EMPTY));
  assert!(matches!(
    &skipped[1],
    Stmt::Locals(_, _, LocalScopeEnd::Explicit)
  ));
  let mut reused = vec![jump(), init(), Stmt::Label(2), init()];
  assert!(!scope_skipped_locals(&mut reused, Registers::EMPTY));
}
