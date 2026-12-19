//! Recover lexical scopes and local declarations from captures and register reuse.

mod capture_prefix;
mod declaration_setup;

use super::allocation::{choice_tests_register, operand_frame_base};
use super::{
  before, block, captures, captures_reusing_branch_slots, expression_captures, fold_captured_calls,
  live_in, new_captures, simplify, Simplification,
};
use crate::func::Constant;
use crate::ir::{CloseKind, Expr, IterationCaptures, LocalScopeEnd, Stmt, UnaryOp};
use crate::pass::{Analyze, Plan, Transform};
use crate::registers::{range, slot as bit, Registers as Live};
use crate::source::OptimizationLevel;
use Expr::*;

fn method_result_slots(setup: &[Stmt]) -> Option<Live> {
  let [Stmt::Set(receiver, object), Stmt::Set(saved, value), Stmt::Set(callee, lookup), Stmt::Set(results, call)] =
    setup
  else {
    return None;
  };
  let ([Reg(base)], [Global(_)], [Reg(saved)], [Reg(source)], [Reg(callee)]) = (
    receiver.as_slice(),
    object.as_slice(),
    saved.as_slice(),
    value.as_slice(),
    callee.as_slice(),
  ) else {
    return None;
  };
  let ([Field(receiver, key)], [Call(target, args, _)]) = (lookup.as_slice(), call.as_slice())
  else {
    return None;
  };
  if *saved != *base + 1
    || source != base
    || callee != base
    || !matches!(**receiver, Reg(reg) if reg == *saved)
    || !matches!(**key, K(_))
    || !matches!(**target, Reg(reg) if reg == *base)
    || !matches!(args.as_slice(), [Reg(reg)] if reg == saved)
    || results.is_empty()
    || !results
      .iter()
      .enumerate()
      .all(|(index, value)| matches!(value, Reg(reg) if *reg == *base + index))
  {
    return None;
  }
  Some(crate::registers::range(*base, *base + results.len()))
}

fn fixed_call_setup(body: &[Stmt], base: usize) -> Option<(usize, Live)> {
  for (index, statement) in body.iter().take(8).enumerate() {
    let (dst, callee, args) = match statement {
      Stmt::Call {
        base: dst,
        expression: Call(callee, args, _),
      } => (dst, callee, args),
      Stmt::Set(dst, source) => match (dst.as_slice(), source.as_slice()) {
        ([Reg(dst)], [Call(callee, args, _)]) => (dst, callee, args),
        ([Reg(dst)], [value])
          if *dst >= base && !matches!(value, Method(..) | Closure { .. } | Spread(_)) =>
        {
          continue;
        }
        _ => return None,
      },
      _ => return None,
    };
    if *dst != base || !matches!(callee.as_ref(), Reg(slot) if *slot == base) {
      return None;
    }
    if !args
      .iter()
      .enumerate()
      .all(|(i, arg)| matches!(arg, Reg(r) if *r == base + i + 1))
    {
      return None;
    }
    let arguments = crate::registers::range(base + 1, base + args.len() + 1);
    return Some((index + 1, arguments));
  }
  None
}

fn call_argument_setup(body: &[Stmt], captured: Live, used: Live) -> Option<usize> {
  let [Stmt::Set(dst, source), tail @ ..] = body else {
    return None;
  };
  let ([Reg(base)], [Up(_) | Global(_)]) = (dst.as_slice(), source.as_slice()) else {
    return None;
  };
  let (length, arguments) = fixed_call_setup(tail, *base)?;
  (arguments & captured & !used != Live::EMPTY).then_some(length + 1)
}

fn method_lookup_base(body: &[Stmt]) -> Option<usize> {
  let [Stmt::Set(saved, object), Stmt::Set(callee, lookup), ..] = body else {
    return None;
  };
  let ([Reg(saved)], [Reg(receiver) | RetainedLocal(receiver)], [Reg(base)], [Field(table, key)]) = (
    saved.as_slice(),
    object.as_slice(),
    callee.as_slice(),
    lookup.as_slice(),
  ) else {
    return None;
  };
  (*saved == *base + 1
    && receiver < base
    && matches!(table.as_ref(), Reg(slot) if slot == saved)
    && matches!(key.as_ref(), K(_)))
  .then_some(*base)
}

fn captured_method_setup(body: &[Stmt], captured: Live, used: Live) -> Option<usize> {
  let base = method_lookup_base(body)?;
  let method_slots = bit(base) | bit(base + 1);
  if captured & method_slots == Live::EMPTY || used & method_slots != Live::EMPTY {
    return None;
  }
  let (length, arguments) = fixed_call_setup(&body[2..], base)?;
  arguments.contains(base + 1).then_some(length + 2)
}

// A private local captured by an arm at function exit cannot remain open in a sibling.
pub(crate) struct ScopeTerminalCaptures<'a> {
  pub incoming: Live,
  pub function: &'a crate::bytecode::NormalizedPrototype<'a>,
  pub optimization: OptimizationLevel,
  pub revisit_nested: bool,
  pub closing_base: Option<usize>,
}

impl Transform<&mut [Stmt]> for ScopeTerminalCaptures<'_> {
  type Output = Live;

  fn apply(&self, body: &mut [Stmt]) -> Self::Output {
    let mut used = self.incoming;
    let mut scoped = Live::EMPTY;
    let last_guard = if matches!(body.last(), Some(Stmt::Return { values, .. }) if values.is_empty())
    {
      body.len().checked_sub(2)
    } else {
      None
    };
    for (index, stmt) in body.iter_mut().enumerate() {
      let ends_function = Some(index) == last_guard;
      let scope = |arm: &mut Vec<Stmt>, incoming| {
        if self.revisit_nested
          && (ends_function || !matches!(arm.as_slice(), [Stmt::If(..) | Stmt::Locals(..)]))
        {
          return Live::EMPTY;
        }
        scope_terminal_arm(arm, incoming, ends_function, self)
      };
      match stmt {
        Stmt::If(test, yes, no) => {
          let incoming = used | test.reads();
          scoped |= scope(yes, incoming) | scope(no, incoming);
        }
        Stmt::ElseIf(arms, tail) => {
          let incoming = arms
            .iter()
            .fold(used, |live, (test, _)| live | test.reads());
          for (_, arm) in arms {
            scoped |= scope(arm, incoming);
          }
          scoped |= scope(tail, incoming);
        }
        _ => {}
      }
      used |= stmt.free_registers();
    }
    scoped & !captures(body)
  }
}

// An elseif can still contain the writes that prepare its condition.
// Descend past them only when neither arm consumes the temporary.
fn prepares_terminal_guard(prefix: &[Stmt], test: &Expr, yes: &[Stmt], no: &[Stmt]) -> bool {
  let tested = test.reads();
  prefix.iter().all(|stmt| {
    matches!(stmt, Stmt::Set(to, _) if matches!(to.as_slice(), [Reg(r)] if tested.contains(*r)))
  }) && captures(prefix) == Live::EMPTY
    && (before(yes, Live::EMPTY, Live::ALL) | before(no, Live::EMPTY, Live::ALL)) & tested == Live::EMPTY
}

fn scope_terminal_arm(
  arm: &mut Vec<Stmt>,
  incoming: Live,
  ends_function: bool,
  scope: &ScopeTerminalCaptures<'_>,
) -> Live {
  let ScopeTerminalCaptures {
    function,
    optimization,
    closing_base,
    ..
  } = *scope;
  match arm.as_mut_slice() {
    [prefix @ .., Stmt::If(test, yes, no)]
      if prefix.is_empty()
        || (optimization == OptimizationLevel::Roundtrip
          && ends_function
          && prepares_terminal_guard(prefix, test, yes, no)) =>
    {
      // An elseif is still a nested if here. Each arm can end independently.
      let incoming = incoming | before(prefix, test.reads(), Live::ALL);
      return scope_terminal_arm(yes, incoming, ends_function, scope)
        | scope_terminal_arm(no, incoming, ends_function, scope);
    }
    [Stmt::Locals(locals, inner, ..)] => {
      return scope_terminal_arm(inner, incoming | *locals, ends_function, scope);
    }
    _ => {}
  }
  let mut tail = arm.as_slice();
  while let Some(Stmt::Locals(_, inner, ..)) = tail.last() {
    tail = inner;
  }
  if !ends_function
    && !matches!(
      tail,
      [.., Stmt::Return { .. }] | [.., Stmt::Return { .. }, Stmt::Close { .. }]
    )
  {
    return Live::EMPTY;
  }
  let captured = capture_prefix::AnalyzeTerminalCaptures.analyze(arm.as_slice());
  if captured == Live::EMPTY {
    return Live::EMPTY;
  }
  // The outer CLOSE of two consecutive exits also covers any
  // uncaptured locals below the first capture. Use its level only on
  // the path containing the inner CLOSE. Registers above that level
  // can still be inputs if they are read before their first write.
  let closing_base = closing_base.filter(|&base| {
    let nested =
      |arm: &[Stmt]| matches!(arm.last(), Some(Stmt::Close {base: inner, ..}) if *inner > base);
    ends_function
      && optimization == OptimizationLevel::Roundtrip
      && matches!(arm.last(), Some(Stmt::If(_, yes, no)) if nested(yes) || nested(no))
  });
  let incoming = closing_base.map_or(incoming, |base| incoming & Live::below(base));
  // A frame in the initial straight-line code can overwrite temporaries
  // from the guard. Release them only while folding the setup. Binding
  // recovery still needs to know which slots existed before the arm.
  let prepare_incoming = if optimization == OptimizationLevel::Roundtrip {
    let base = arm
      .iter()
      .take_while(|s| matches!(s, Stmt::Set(..) | Stmt::Call { .. } | Stmt::List(..)))
      .filter_map(operand_frame_base)
      .min();
    base.map_or(incoming, |base| {
      incoming & (Live::below(base) | before(arm, Live::EMPTY, Live::ALL))
    })
  } else {
    incoming
  };
  fold_terminal_call_setups(arm, incoming, captured, function, optimization);
  capture_prefix::FoldPrivateCaptureSetup {
    incoming: prepare_incoming,
    captured,
    constants: function.constant_pool(),
    optimization,
  }
  .apply(arm);
  let plan = PlanTerminalBindings {
    incoming,
    bindings: captured | closing_base.map_or(Live::EMPTY, bit),
    ends_function,
    optimization,
  }
  .plan(arm);
  plan.apply(arm)
}

fn fold_terminal_call_setups(
  arm: &mut Vec<Stmt>,
  incoming: Live,
  captured: Live,
  function: &crate::bytecode::NormalizedPrototype<'_>,
  optimization: OptimizationLevel,
) {
  let mut used = incoming | before(arm, Live::EMPTY, Live::ALL);
  let mut index = 0;
  while index < arm.len() {
    let method = arm
      .get(index..index + 4)
      .and_then(method_result_slots)
      .filter(|&slots| slots & used == Live::EMPTY && slots & captured != Live::EMPTY)
      .map(|_| 4);
    let length = method
      .or_else(|| call_argument_setup(&arm[index..], captured, used))
      .or_else(|| captured_method_setup(&arm[index..], captured, used));
    if let Some(length) = length {
      // Fold the call before scoping locals that reuse its receiver or
      // argument slots. Those temporaries precede the captured bindings.
      let mut setup = arm.drain(index..index + length).collect();
      block(
        &mut setup,
        function,
        Live::EMPTY,
        used,
        optimization,
        Default::default(),
      );
      arm.splice(index..index, setup);
    }
    used |= arm[index].free_registers();
    index += 1;
  }
}

struct PlanTerminalBindings {
  incoming: Live,
  bindings: Live,
  ends_function: bool,
  optimization: OptimizationLevel,
}

struct TerminalBindings {
  initializers: Vec<(usize, Live)>,
  remove_trailing_close: bool,
}

impl Plan<&[Stmt]> for PlanTerminalBindings {
  type Output = TerminalBindings;

  fn plan(&self, arm: &[Stmt]) -> Self::Output {
    let mut seen = self.incoming | before(arm, Live::EMPTY, Live::ALL);
    // A recursive closure captures its own cell without reading its old
    // contents. At the start of a terminal arm this can be the binding's
    // first use. Keep earlier bindings and any path crossing a label.
    let recursive = arm.first().and_then(|first| {
      let r = first.closure_initializer()?;
      (self.optimization == OptimizationLevel::Readable
        && !self.incoming.contains(r)
        && new_captures(first).contains(r)
        && !Stmt::any_in(arm, |stmt| {
          matches!(stmt, Stmt::Label(_) | Stmt::Goto { .. })
        }))
      .then_some(bit(r))
    });
    let reused = if self.optimization == OptimizationLevel::Roundtrip {
      captures_reusing_branch_slots(arm, seen, self.bindings)
    } else {
      Live::EMPTY
    };
    let initializers: Vec<_> = arm
      .iter()
      .enumerate()
      .filter_map(|(index, stmt)| {
        let fresh = if index == 0 && recursive.is_some() {
          recursive
        } else {
          stmt
            .local_initializer()
            .filter(|slots| *slots & seen == Live::EMPTY && *slots & self.bindings != Live::EMPTY)
        };
        seen |= match stmt {
          Stmt::If(..)
          | Stmt::ElseIf(..)
          | Stmt::For(..)
          | Stmt::Each(..)
          | Stmt::While(..)
          | Stmt::Repeat(..) => stmt.free_registers() & !reused,
          _ => stmt.free_registers(),
        };
        fresh.map(|slots| (index, slots))
      })
      .collect();
    // At function exit the inferred scopes can discharge the trailing CLOSE.
    let inferred = initializers
      .iter()
      .fold(Live::EMPTY, |slots, (_, more)| slots | *more);
    let remove_trailing_close = self.ends_function
      && matches!(arm.last(), Some(Stmt::Close { slots, .. }) if *slots & !inferred == Live::EMPTY);
    TerminalBindings {
      initializers,
      remove_trailing_close,
    }
  }
}

impl Transform<&mut Vec<Stmt>> for TerminalBindings {
  type Output = Live;

  fn apply(&self, arm: &mut Vec<Stmt>) -> Self::Output {
    if self.remove_trailing_close {
      arm.pop();
    }
    // Keep the whole initializer together, including any uncaptured results.
    let mut scoped = Live::EMPTY;
    for &(index, slots) in self.initializers.iter().rev() {
      let suffix = arm.split_off(index);
      arm.push(Stmt::locals(slots, suffix));
      scoped |= slots;
    }
    scoped
  }
}

pub(crate) struct RecoverCloseScopes<'a> {
  pub incoming: Live,
  pub implicit: Live,
  pub constants: &'a [Constant],
  pub optimization: OptimizationLevel,
  pub try_capture_scopes: bool,
}

impl Transform<&mut Vec<Stmt>> for RecoverCloseScopes<'_> {
  type Output = ();

  fn apply(&self, body: &mut Vec<Stmt>) {
    let Self {
      incoming,
      implicit,
      constants,
      optimization,
      try_capture_scopes,
    } = *self;
    let settings = Simplification {
      try_capture_scopes,
      ..Simplification::new(constants, Live::EMPTY, Live::EMPTY, optimization)
    };
    // A closure in a call argument can capture one local while the
    // results initialize others in the same block. Recover the call
    // before locating those declarations and trimming their CLOSE.
    if optimization == OptimizationLevel::Roundtrip || try_capture_scopes {
      fold_captured_calls(body, Live::EMPTY, Live::EMPTY, &settings);
    }
    trim_closes(body, Live::EMPTY, Live::EMPTY, None, &settings);
    scope_entry_close(body, incoming, implicit, &settings);
    if optimization == OptimizationLevel::Roundtrip {
      scope_closes(body, incoming, ClosePosition::Function, &settings);
      discard_unused_return_joins(body);
    }
  }
}

fn discard_unused_return_joins(body: &mut Vec<Stmt>) {
  body.retain_mut(|stmt| {
    match stmt {
      Stmt::Close {
        kind: CloseKind::ReturnJoin,
        ..
      } => return false,
      Stmt::If(_, yes, no) | Stmt::While(yes, _, no, ..) => {
        discard_unused_return_joins(yes);
        discard_unused_return_joins(no);
      }
      Stmt::ElseIf(arms, tail) => {
        for (_, arm) in arms {
          discard_unused_return_joins(arm);
        }
        discard_unused_return_joins(tail);
      }
      Stmt::Locals(_, body, ..)
      | Stmt::For(_, _, body, _)
      | Stmt::Each(_, _, _, body, _)
      | Stmt::Repeat(body, ..) => discard_unused_return_joins(body),
      _ => {}
    }
    true
  });
}

#[derive(Clone, Copy)]
struct IterationScope {
  reserved: Live,
  shared_close: Live,
  on_break: Live,
}

fn scope_bindings(slots: Live, kind: &CloseKind) -> Option<Live> {
  match kind {
    CloseKind::Scope(lexical) => Some(slots | *lexical),
    CloseKind::ReturnJoin => Some(slots),
    CloseKind::Break(_) => None,
  }
}

// Lua 5.2 and 5.3 can thread a branch exit through the enclosing block's close.
// Both jumps then name the lower register. Keep a binding already open
// on entry (or read before assignment) for the outer close.
fn separate_arm_close(arm: &mut [Stmt], following: Option<&Stmt>, open: Live, on_break: Live) {
  let Some(Stmt::Close {
    base: outer,
    slots: enclosing,
    kind,
    ..
  }) = following
  else {
    return;
  };
  let Some((Stmt::Close { slots, base, .. }, prefix)) = arm.split_last_mut() else {
    return;
  };
  if *base != *outer {
    return;
  }
  let Some(enclosing) = scope_bindings(*enclosing, kind) else {
    return;
  };
  let shared = enclosing & (open | before(prefix, Live::EMPTY, on_break));
  let Some(last) = shared.iter().last() else {
    return;
  };
  *slots &= !shared;
  *base = last + 1;
}

// A close threaded through a loop latch can name the first body slot
// even when some of those locals were declared outside this arm.
fn narrow_arm_base(body: &mut [Stmt]) {
  let Some((
    Stmt::Close {
      base,
      slots,
      kind: CloseKind::Scope(_),
      ..
    },
    prefix,
  )) = body.split_last_mut()
  else {
    return;
  };
  let Some(first) = prefix
    .first()
    .and_then(Stmt::local_initializer)
    .and_then(|locals| locals.iter().next())
  else {
    return;
  };
  if first > *base
    && slots
      .iter()
      .next()
      .is_some_and(|captured| first <= captured)
  {
    *base = first;
  }
}

// A physical register can be reused many times. Only close bindings that
// might already be open on this path. Loop exits include early breaks.
fn trim_closes(
  body: &mut Vec<Stmt>,
  mut open: Live,
  exit: Live,
  iteration: Option<IterationScope>,
  settings: &Simplification<'_>,
) -> Live {
  let on_break = iteration.map_or(Live::ALL, |scope| scope.on_break);
  let mut live = exit;
  let mut exits = Vec::with_capacity(body.len());
  for stmt in body.iter().rev() {
    exits.push(live);
    live = live_in(stmt, live, on_break);
  }
  for (index, after) in exits.into_iter().rev().enumerate() {
    let (stmt, following) = body[index..].split_first_mut().unwrap();
    let split = |arm: &mut [Stmt], open| separate_arm_close(arm, following.first(), open, on_break);
    match stmt {
      Stmt::Close { slots, kind, .. } => {
        *slots &= open;
        // A break closes its own exit edge. A jump to a later label can
        // still carry the enclosing bindings across that break.
        if !matches!(kind, CloseKind::Break(_)) {
          open &= !*slots;
        }
      }
      Stmt::Goto { site, .. } => {
        if let Some(scope) = site.scope {
          // The jump never falls through. Even a slot that stays open
          // in the VM no longer names this binding in the source.
          open &= !scope.bindings();
        }
      }
      Stmt::If(test, yes, no) => {
        open |= expression_captures(test);
        split(yes, open);
        split(no, open);
        let from_yes = trim_closes(yes, open, after, iteration, settings);
        let from_no = trim_closes(no, open, after, iteration, settings);
        scope_branch(yes, open, iteration, settings);
        scope_branch(no, open, iteration, settings);
        open = from_yes | from_no;
      }
      Stmt::ElseIf(arms, tail) => {
        let mut joined = Live::EMPTY;
        for (test, b) in arms {
          open |= expression_captures(test);
          split(b, open);
          joined |= trim_closes(b, open, after, iteration, settings);
          scope_branch(b, open, iteration, settings);
        }
        split(tail, open);
        let from_tail = trim_closes(tail, open, after, iteration, settings);
        scope_branch(tail, open, iteration, settings);
        open = joined | from_tail;
      }
      Stmt::Locals(slots, nested, end) => {
        // A declaration can reuse a register whose outer binding is still open.
        let inner = trim_closes(nested, open & !*slots, after & !*slots, iteration, settings);
        if matches!(end, LocalScopeEnd::Label(_)) {
          scope_branch(nested, open, iteration, settings);
        }
        open = (open & *slots) | (inner & !*slots);
      }
      Stmt::While(setup, test, b, Some(scope)) => {
        open |= trim_closes(
          setup,
          open | scope.captures.carried,
          Live::ALL,
          None,
          settings,
        );
        open |= expression_captures(test);
        open |= scope_iteration(b, open, after, scope.first_local, &scope.captures, settings);
      }
      Stmt::While(setup, _, b, None) => {
        open |= captures(setup) | captures(b);
        trim_closes(setup, open, Live::ALL, None, settings);
        trim_closes(b, open, Live::ALL, None, settings);
      }
      Stmt::For(first, _, b, slots) => {
        open |= scope_iteration(b, open, after, *first + 1, slots, settings);
      }
      Stmt::Each(first, count, _, b, slots) => {
        open |= scope_iteration(b, open, after, *first + *count, slots, settings);
      }
      Stmt::Repeat(b, _, Some(scope), _) => {
        open |= scope_iteration(b, open, after, scope.first_local, &scope.captures, settings);
      }
      Stmt::Repeat(b, _, None, _) => {
        open |= captures(b);
        trim_closes(b, open, Live::ALL, None, settings);
      }
      _ => open |= new_captures(stmt),
    }
  }
  body.retain(|stmt| !stmt.empty_close());
  open
}

fn scope_iteration(
  body: &mut Vec<Stmt>,
  open: Live,
  after: Live,
  first_body_local: usize,
  slots: &IterationCaptures,
  settings: &Simplification<'_>,
) -> Live {
  let scope = IterationScope {
    reserved: Live::below(first_body_local),
    shared_close: slots.shared_close,
    // When an enclosing iteration has unknown live values, the bytecode
    // exit still shows which slots an early break can carry out.
    on_break: after & slots.live_at_exit,
  };
  // The enclosing loop may conservatively count every nested capture
  // as open. For slots local to this iteration the graph tells us
  // exactly which captures can reach its header, including back edges.
  let entry = (open & scope.reserved) | slots.carried;
  trim_closes(body, entry, Live::ALL, Some(scope), settings);
  // The lift already decided which iterator bindings close lexically.
  // Only declarations made in the body can introduce another scope here.
  scope_closes(
    body,
    entry | scope.reserved,
    ClosePosition::Iteration(scope),
    settings,
  );
  captures(body) & !slots.lexical
}

#[derive(Clone, Copy)]
enum ClosePosition {
  BeforeEnd,
  Iteration(IterationScope),
  BranchEnd,
  Function,
}

fn adjacent_close_locals(
  prefix: &[Stmt],
  slots: Live,
  outside: Live,
) -> Option<(usize, Vec<Live>)> {
  let first = (0..256).find(|&reg| slots.contains(reg))?;
  let end = (first..256).rfind(|&reg| slots.contains(reg))? + 1;
  if range(first, end) & outside != Live::EMPTY {
    return None;
  }
  let start = prefix.iter().rposition(|stmt| {
    stmt
      .local_initializer()
      .is_some_and(|locals| locals.contains(first))
  })?;
  let mut next = first;
  let mut declarations = Vec::new();
  // Adjacent declarations can include an uncaptured local between bindings
  // that share a close. Preserve their original order and slot positions.
  for stmt in &prefix[start..] {
    let locals = stmt.local_initializer()?;
    // CALL returns into its own frame. A copy down to an earlier
    // register updates a binding that was already in scope.
    if matches!(stmt, Stmt::Set(_, values)
      if matches!(values.as_slice(), [Call(.., base) | Method(.., base)] if *base > next))
    {
      return None;
    }
    let limit = next + locals.count();
    if limit > end || locals != range(next, limit) {
      return None;
    }
    declarations.push(locals);
    next = limit;
    if next == end {
      return Some((start, declarations));
    }
  }
  None
}

struct PreparedDeclarations {
  start: usize,
  end: usize,
  bindings: Vec<Live>,
  setup: Vec<Stmt>,
}

fn allocates_above(value: &Expr, end: usize) -> bool {
  let above = |value: &Expr| allocates_above(value, end);
  match value {
    Call(callee, args, base) | Method(callee, _, args, base) => {
      *base >= end && above(callee) && args.iter().all(above)
    }
    Table { base, fields, .. } => {
      *base >= end
        && fields
          .iter()
          .all(|(key, value)| key.as_ref().is_none_or(above) && above(value))
    }
    Closure { base, .. } => *base >= end,
    Field(a, b) | Binary(_, a, b, None) => above(a) && above(b),
    Binary(_, a, b, Some(base)) => *base >= end && above(a) && above(b),
    Unary(_, value) | Spread(value) | SingleResult(value) => above(value),
    _ => true,
  }
}

pub(super) fn preserves_declaration_frame(
  stmt: &Stmt,
  locals: Live,
  end: usize,
  inside_iterator: bool,
  try_capture_scopes: bool,
) -> bool {
  let above = |value: &Expr| allocates_above(value, end);
  let preserves = |stmt: &Stmt| {
    preserves_declaration_frame(stmt, locals, end, inside_iterator, try_capture_scopes)
  };
  let block = |body: &[Stmt]| body.iter().all(preserves);
  let arm = |body: &[Stmt]| {
    body
      .iter()
      .all(|stmt| direct_local_update(stmt, locals) || preserves(stmt))
  };
  match stmt {
    Stmt::Set(to, values) => {
      // A direct closure write to a lower binding uses no temporary
      // in the declaration frame. Lua 5.1 can target that slot in place.
      if matches!((to.as_slice(), values.as_slice()),
        ([Reg(dst)], [Closure {base, ..}]) if dst == base && *dst < end && !locals.contains(*dst))
      {
        return true;
      }
      // A call staged above the frame can update several existing
      // locals through the following copies without redeclaring them.
      if to.len() > 1
        && to.iter().all(|target| matches!(target, RetainedLocal(_)))
        && matches!(values.as_slice(), [Spread(value) | SingleResult(value)] if matches!(value.as_ref(), Call(..) | Method(..)))
      {
        return values.iter().all(above);
      }
      to.iter().enumerate().all(|(index, target)| match target {
        // A copy from above the frame assigns to an already active local.
        RetainedLocal(slot) if locals.contains(*slot) && try_capture_scopes => true,
        Reg(slot) | RetainedLocal(slot) if locals.contains(*slot) => {
          to.len() == values.len()
            && match values.get(index) {
              Some(Reg(src) | RetainedLocal(src)) => *src >= end,
              // A lookup or call can stage an operand above the local
              // before an operator writes its result down into the slot.
              // The declaration belongs before that operand's setup.
              Some(value @ (Unary(..) | Binary(..)))
                if try_capture_scopes && value.reads() & !Live::below(end) != Live::EMPTY =>
              {
                true
              }
              // Short-circuiting a local into another local can skip
              // a lookup. Both paths still write this binding in place.
              Some(Binary("and" | "or", ..)) if try_capture_scopes && locals.count() > 1 => true,
              Some(Binary("+" | "-" | "*" | "/" | "^" | "%", left, right, None)) => {
                matches!(left.as_ref(), Reg(r) | RetainedLocal(r) if r == slot)
                  && matches!(right.as_ref(), Reg(_) | RetainedLocal(_) | K(_))
              }
              Some(Call(_, _, base) | Method(_, _, _, base)) => *base >= end,
              // GETTABLE can update an active local directly when its
              // operands already occupy registers or constant slots.
              Some(Field(table, key)) if try_capture_scopes => {
                to.len() == 1
                  && matches!(table.as_ref(), Reg(_) | RetainedLocal(_) | TableUpvalue(_))
                  && matches!(key.as_ref(), Reg(_) | RetainedLocal(_) | K(_))
              }
              // Iterator controls already occupy the slots above this
              // local. An update can target the active binding directly.
              _ => inside_iterator && to.len() == 1,
            }
        }
        _ => above(target),
      }) && values.iter().all(above)
    }
    Stmt::Call { base, expression } => *base >= end && above(expression),
    Stmt::List(_, _, values) | Stmt::Return { values, .. } => values.iter().all(above),
    Stmt::If(test, yes, no) => above(test) && arm(yes) && arm(no),
    Stmt::ElseIf(arms, tail) => {
      arms.iter().all(|(test, body)| above(test) && arm(body)) && arm(tail)
    }
    Stmt::Locals(slots, body, ..) => *slots & Live::below(end) == Live::EMPTY && arm(body),
    Stmt::For(_, bounds, body, frame) | Stmt::Each(_, _, bounds, body, frame) => {
      frame.base >= end
        && bounds.iter().all(above)
        && body
          .iter()
          .all(|stmt| preserves_declaration_frame(stmt, locals, end, true, try_capture_scopes))
    }
    Stmt::While(setup, test, body, _) => block(setup) && above(test) && arm(body),
    Stmt::Repeat(body, test, ..) => above(test) && arm(body),
    Stmt::Close {
      base, slots, kind, ..
    } => {
      // A break's close can use the loop base even when it only closes
      // a nested capture. That edge never reaches the later declaration.
      *slots & locals == Live::EMPTY && (*base >= end || matches!(kind, CloseKind::Break(_)))
    }
    Stmt::Break | Stmt::Label(_) | Stmt::Goto { .. } | Stmt::Empty => true,
  }
}

// Tests and choices on registers or constants need no intervening
// result slot. All paths can assign directly to the same active local.
fn direct_choice(value: &Expr) -> bool {
  match value {
    Reg(_) | RetainedLocal(_) | K(_) | Bool(_) | Nil => true,
    Binary("and" | "or", left, right, None) => direct_choice(left) && direct_choice(right),
    Binary("==" | "~=" | "<" | "<=" | ">" | ">=", left, right, None) => [left, right]
      .into_iter()
      .all(|v| matches!(v.as_ref(), Reg(_) | RetainedLocal(_) | K(_) | Bool(_) | Nil)),
    Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) => direct_choice(inner),
    _ => false,
  }
}

fn direct_local_update(stmt: &Stmt, locals: Live) -> bool {
  let Stmt::Set(to, from) = stmt else {
    return false;
  };
  let ([Reg(slot) | RetainedLocal(slot)], [value]) = (to.as_slice(), from.as_slice()) else {
    return false;
  };
  let value = match value {
    RetainedInitializer(inner) => inner.as_ref(),
    value => value,
  };
  // These simple assignments write straight into the active local.
  locals.contains(*slot)
    && match value {
      Global(_) | Up(_) | Varargs => true,
      Closure { base, .. } => base == slot,
      Field(table, key) => {
        matches!(table.as_ref(), Reg(_) | RetainedLocal(_) | TableUpvalue(_))
          && matches!(key.as_ref(), Reg(_) | RetainedLocal(_) | K(_))
      }
      Binary("+" | "-" | "*" | "/" | "^" | "%", left, right, None) => [left, right]
        .iter()
        .all(|v| matches!(v.as_ref(), Reg(_) | RetainedLocal(_) | K(_))),
      Unary(UnaryOp::Minus | UnaryOp::Length, inner) => {
        matches!(inner.as_ref(), Reg(_) | RetainedLocal(_) | K(_))
      }
      _ => direct_choice(value),
    }
}

fn prepare_adjacent_locals(
  prefix: &[Stmt],
  frame: std::ops::Range<usize>,
  complete: bool,
  outside: Live,
  live_at: impl Fn(usize) -> Live,
  open: Live,
  settings: &Simplification<'_>,
) -> Option<PreparedDeclarations> {
  let (base, end) = (frame.start, frame.end);
  let locals = range(base, end);
  if locals & outside != Live::EMPTY {
    return None;
  }
  let settings = Simplification {
    parameters: Live::below(base),
    ..*settings
  };
  let plan_setup = declaration_setup::PlanDeclarationSetup {
    frame,
    open,
    try_capture_scopes: settings.try_capture_scopes,
  };
  let prepare = |end| {
    let (start, mut setup) = plan_setup.plan(&prefix[..end])?;
    // Earlier initializer operands can reuse the registers where later
    // declarations will live. Check their completed writes after folding.
    simplify(
      &mut setup,
      live_at(end) | locals,
      Live::EMPTY,
      open,
      &settings,
    );
    let (0, bindings) = adjacent_close_locals(&setup, locals, outside)? else {
      return None;
    };
    Some(PreparedDeclarations {
      start,
      end,
      bindings,
      setup,
    })
  };
  // A nil or multi-result initializer can be followed by assignments
  // before the first capture. Keep the declaration separate from those
  // updates when they allocate all their temporaries above it.
  if let Some(start) = declaration_start(prefix, locals, end) {
    return frame_declaration(prefix, locals, start);
  }
  let adjacent = complete.then(|| prepare(prefix.len())).flatten();
  adjacent.or_else(|| {
    let last = prefix.iter().rposition(|stmt| {
      !preserves_declaration_frame(stmt, locals, end, false, settings.try_capture_scopes)
    })?
      + 1;
    // Uses before the first capture still read this binding. Fold only
    // its initializer, leaving intervening effects in their original order.
    (last < prefix.len()).then(|| prepare(last)).flatten()
  })
}

fn nil_bindings(stmt: &Stmt) -> Option<Live> {
  let Stmt::Set(_, values) = stmt else {
    return None;
  };
  match values.as_slice() {
    [Nil] => stmt.local_initializer(),
    [RetainedInitializer(value)] if matches!(value.as_ref(), Nil) => stmt.local_initializer(),
    _ => None,
  }
}

fn earlier_declaration(prefix: &[Stmt], base: usize, outside: Live) -> Option<(usize, Live)> {
  let bindings = prefix
    .iter()
    .rev()
    .filter_map(nil_bindings)
    .find(|bindings| bindings.contains(base))?;
  let end = base + bindings.count();
  if bindings != range(base, end) || bindings & outside != Live::EMPTY {
    return None;
  }
  declaration_start(prefix, bindings, end).map(|index| (index, bindings))
}

fn frame_declaration(prefix: &[Stmt], locals: Live, start: usize) -> Option<PreparedDeclarations> {
  let Stmt::Set(targets, values) = &prefix[start] else {
    return None;
  };
  Some(PreparedDeclarations {
    start,
    end: start + 1,
    bindings: vec![locals],
    setup: vec![Stmt::Set(targets.clone(), values.clone())],
  })
}

fn declaration_start(prefix: &[Stmt], locals: Live, end: usize) -> Option<usize> {
  let nil = |stmt: &Stmt| nil_bindings(stmt) == Some(locals);
  let mut start = prefix
    .iter()
    .rposition(|stmt| nil(stmt) || locals.count() > 1 && stmt.call_initializer() == Some(locals))?;
  // A loop using a forward-declared slot can be followed by a reset
  // to nil before its first capture. A second declaration would put
  // the captured local in a new block with its own closing level.
  if nil(&prefix[start]) {
    if let Some(previous) = prefix[..start].iter().rposition(nil) {
      let middle = &prefix[previous + 1..start];
      if middle.iter().any(|stmt| {
        matches!(stmt, Stmt::Each(..) | Stmt::For(..))
          && stmt.free_registers() & locals != Live::EMPTY
      }) && middle
        .iter()
        .all(|stmt| preserves_declaration_frame(stmt, locals, end, false, true))
      {
        start = previous;
      }
    }
  }
  // A single LOADNIL can also set up a temporary. Accept a direct update
  // immediately after it, or after a call starts just above the local
  // and confirms that its slot stayed occupied.
  let mut active = locals.count() > 1;
  prefix[start + 1..]
    .iter()
    .enumerate()
    .all(|(offset, stmt)| {
      active |= matches!(stmt, Stmt::Call { base, .. } if *base == end);
      preserves_declaration_frame(stmt, locals, end, false, true)
        || nil(stmt)
        || (active || offset == 0) && direct_local_update(stmt, locals)
    })
    .then_some(start)
}

fn prepare_adjacent_closures(
  prefix: &[Stmt],
  first: usize,
  captured_end: usize,
  closes: Live,
  outside: Live,
) -> Option<PreparedDeclarations> {
  let mut setup = Vec::new();
  for (slot, initializer) in (first..).zip(prefix) {
    let Stmt::Set(targets, values) = initializer else {
      break;
    };
    if !matches!((targets.as_slice(), values.as_slice()), ([Reg(destination)], [Closure { base, .. }])
      if *destination == slot && *base == slot)
      || !closes.contains(slot)
      || outside.contains(slot)
      || new_captures(initializer) & !Live::below(slot) != Live::EMPTY
    {
      break;
    }
    setup.push(Stmt::Set(targets.clone(), values.clone()));
  }
  let end = setup.len();
  let next = first + end;
  // Later users may mention just one of the closures. Keep the whole
  // declaration run if the remaining slots belong to the same close.
  (next > captured_end).then(|| PreparedDeclarations {
    start: 0,
    end,
    bindings: (first..next).map(bit).collect(),
    setup,
  })
}

// The first capture can be the function's own declaration. Its slot
// may have held an earlier operand, for example the value in a field
// store or a call argument. A preceding unresolved write can instead
// be a forward declaration that still needs its own initializer.
fn recursive_declaration(stmt: &Stmt, prefix: &[Stmt], captured: Live) -> Option<usize> {
  let dst = stmt.closure_initializer()?;
  if !captured.contains(dst) {
    return None;
  }
  let mut consumed = false;
  for previous in prefix.iter().rev() {
    if let Stmt::Set(to, from) = previous {
      if to
        .iter()
        .any(|target| matches!(target, Reg(r) | RetainedLocal(r) if *r == dst))
      {
        return (consumed && !matches!(from.as_slice(), [Nil | RetainedInitializer(_)]))
          .then_some(dst);
      }
    }
    consumed |= previous.free_registers().contains(dst);
  }
  Some(dst)
}

// A field store can prepare either a table or a key immediately below
// its closure. If neither operand survives, a later binding sharing this
// CLOSE can reuse the scratch slot.
fn temporary_closure_operand(body: &[Stmt], on_break: Live) -> Option<usize> {
  let [closure, Stmt::Set(to, from), tail @ ..] = body else {
    return None;
  };
  let dst = closure.closure_initializer()?;
  // A closure below a captured binding updates a live local directly.
  // Neither it nor the preceding slot is a temporary in this frame.
  if new_captures(closure) & !Live::below(dst + 1) != Live::EMPTY {
    return None;
  }
  let ([Field(table, key)], [Reg(source)]) = (to.as_slice(), from.as_slice()) else {
    return None;
  };
  let operand = dst.checked_sub(1)?;
  (dst == *source
    && [table.as_ref(), key.as_ref()]
      .iter()
      .any(|expr| matches!(expr,Reg(slot) if *slot==operand))
    && before(tail, Live::EMPTY, on_break) & range(operand, dst + 1) == Live::EMPTY)
    .then_some(operand)
}

// An outer record can still have outstanding field operands when
// one of its nested fields captures a local. Only follow the operand
// pair while neither slot is overwritten, and require both to die at
// the store. Otherwise the slots can belong to later declarations.
fn pending_record_operand(
  body: &[Stmt],
  first: usize,
  end: usize,
  on_break: Live,
) -> Option<usize> {
  let mut live = range(first, end);
  let mut lowest = None;
  for (index, stmt) in body.iter().enumerate() {
    if live.count() < 2 {
      break;
    }
    let Stmt::Set(targets, values) = stmt else {
      break;
    };
    if let ([Field(table, key)], [Reg(value)]) = (targets.as_slice(), values.as_slice()) {
      if let Some(operand) = value.checked_sub(1) {
        if live.contains(operand)
          && live.contains(*value)
          && [table.as_ref(), key.as_ref()]
            .iter()
            .any(|expr| matches!(expr,Reg(slot) if *slot==operand))
          && before(&body[index + 1..], Live::EMPTY, on_break) & range(operand, value + 1)
            == Live::EMPTY
        {
          lowest = Some(operand);
          live &= Live::below(operand);
        }
      }
    }
    for target in targets.iter() {
      if let Reg(slot) | RetainedLocal(slot) = target {
        live &= !bit(*slot);
      }
    }
  }
  lowest
}

fn prepare_close_declarations(
  prefix: &[Stmt],
  base: usize,
  slots: Live,
  outside: Live,
  open: Live,
  on_break: Live,
  settings: &Simplification<'_>,
) -> Option<Vec<PreparedDeclarations>> {
  let mut groups = Vec::new();
  let mut next_slot = base;
  let mut previous = 0;
  for (index, stmt) in prefix.iter().enumerate() {
    let captured = new_captures(stmt) & slots & !Live::below(next_slot);
    if captured == Live::EMPTY {
      continue;
    }
    let recursive = if settings.optimization == OptimizationLevel::Roundtrip {
      recursive_declaration(stmt, &prefix[..index], captured)
    } else {
      None
    };
    // A recursive function and a closing declaration both expose
    // slots in their own initializer. TBC may mark just one of several
    // results. Keep the complete declaration at that instruction.
    let closing = match stmt {
      Stmt::Set(dst, _) if dst.closing_slot().is_some_and(|r| captured.contains(r)) => {
        stmt.local_initializer()
      }
      _ => None,
    };
    let declaration = recursive.map(bit).or(closing);
    // First recover any lower locals declared before this instruction.
    let captured_end = declaration
      .and_then(|regs| regs.iter().next())
      .unwrap_or_else(|| captured.iter().last().unwrap() + 1);
    // A higher local may already be declared before a closure first
    // captures a lower binding. Try recovering both declarations together.
    let end = if declaration.is_none() && settings.optimization == OptimizationLevel::Roundtrip {
      let live = before(&prefix[index..], Live::EMPTY, on_break);
      // A fresh declaration can be overwritten before its first read.
      // Other dead slots may still be temporaries for the closure.
      let assigned = prefix[previous..index]
        .last()
        .and_then(Stmt::local_initializer)
        .unwrap_or_default();
      let end = (slots & (live | assigned))
        .iter()
        .last()
        .map_or(captured_end, |last| (last + 1).max(captured_end));
      // A merged LOADNIL or multi-result call can initialize locals above
      // a captured one. Recover that whole declaration before a lower
      // binding consumes it as part of its initializer.
      let group_end = prefix[previous..index].iter().rev().find_map(|stmt| {
        let locals = nil_bindings(stmt).or_else(|| stmt.call_initializer())?;
        (locals & slots != Live::EMPTY && (locals.contains(end - 1) || locals.contains(end)))
          .then(|| locals.iter().last().unwrap() + 1)
      });
      let end = end.max(group_end.unwrap_or(end));
      // Loop controls are temporaries even if those slots are captured
      // later. A closure declared in its own captured slot starts just
      // above the preceding locals, including any uncaptured ones.
      let end = match stmt {
        Stmt::For(.., frame) | Stmt::Each(.., frame) => end.min(frame.base.max(captured_end)),
        _ => stmt
          .closure_initializer()
          .filter(|&dst| dst > end && slots.contains(dst))
          .unwrap_or(end),
      };
      if end > captured_end {
        temporary_closure_operand(&prefix[index..], on_break).map_or(end, |operand| {
          let upper = operand.clamp(captured_end, end);
          pending_record_operand(&prefix[index..], captured_end, upper, on_break).unwrap_or(upper)
        })
      } else {
        end
      }
    } else {
      captured_end
    };
    while next_slot < captured_end {
      let pinned = open | (slots & Live::below(next_slot));
      let setup = &prefix[previous..index];
      let prepare = |limit, stop| {
        prepare_adjacent_locals(
          &setup[..stop],
          next_slot..limit,
          stop < setup.len() || limit >= captured_end,
          outside,
          |end| before(&prefix[previous + end..], Live::EMPTY, on_break),
          pinned,
          settings,
        )
      };
      // One closure can first capture several locals with the same close,
      // even when earlier effects separate their declarations.
      let closures = (settings.optimization == OptimizationLevel::Roundtrip)
        .then(|| {
          prepare_adjacent_closures(
            &prefix[previous..index],
            next_slot,
            captured_end,
            slots,
            outside,
          )
        })
        .flatten();
      let (limit, mut group) = if let Some(group) = closures {
        (next_slot + group.bindings.len(), group)
      } else {
        // The last assignment can look like the first of a group of
        // adjacent locals. Prefer the earlier binding when intervening
        // statements, including reads, preserve its slot.
        let prior = earlier_declaration(setup, next_slot, outside)
          .filter(|(_, bindings)| next_slot + bindings.count() <= end);
        if let Some((start, bindings)) = prior {
          let limit = next_slot + bindings.count();
          // A clear immediately after a scalar call can release its
          // result before a higher local is captured. Starting a new
          // binding here would leave the result in a lower slot.
          let previous_call = start.checked_sub(1).is_some_and(|at| {
            matches!(&setup[at], Stmt::Set(to, values)
              if matches!((to.as_slice(), values.as_slice()),
                ([Reg(dst)], [Call(.., base) | Method(.., base)])
                  if *dst == next_slot && base == dst))
          });
          let earlier = (bindings.count() == 1 && previous_call)
            .then(|| prepare(limit, start))
            .flatten();
          (
            limit,
            earlier.or_else(|| frame_declaration(setup, bindings, start))?,
          )
        } else {
          (next_slot + 1..=end)
            .rev()
            .find_map(|limit| prepare(limit, setup.len()).map(|group| (limit, group)))?
        }
      };
      next_slot = limit;
      group.start += previous;
      group.end += previous;
      previous = group.end;
      groups.push(group);
    }
    if let (Some(bindings), Stmt::Set(to, from)) = (declaration, stmt) {
      if bindings != range(next_slot, next_slot + bindings.count())
        || outside & bindings != Live::EMPTY
      {
        return None;
      }
      let mut values = from.clone();
      if let [Closure {
        recursive_declaration,
        ..
      }] = values.as_mut_slice()
      {
        *recursive_declaration |= recursive.is_some();
      }
      groups.push(PreparedDeclarations {
        start: index,
        end: index + 1,
        bindings: vec![bindings],
        setup: vec![Stmt::Set(to.clone(), values)],
      });
      next_slot += bindings.count();
    }
    // Only advance past a statement that we placed in a declaration.
    // A later capture may need a local initialized before this closure,
    // or the closure itself as an uncaptured intermediate binding.
    if declaration.is_some() || settings.optimization != OptimizationLevel::Roundtrip {
      previous = index + 1;
    }
    if slots & !Live::below(next_slot) == Live::EMPTY {
      return Some(groups);
    }
  }
  None
}

// Lua decides whether a break closes a local in source order, once parsing
// a closure has marked the enclosing block as having upvalues.
fn iteration_breaks_match(
  body: &[Stmt],
  slots: Live,
  captured: &mut Live,
  shared_close: Live,
  occupied_at: &dyn Fn(usize) -> Live,
) -> bool {
  let mut preceding_close = (Live::EMPTY, Live::EMPTY);
  for (index, stmt) in body.iter().enumerate() {
    let occupied = occupied_at(index);
    let nested_occupied = |_| occupied;
    match stmt {
      Stmt::Break => {
        let (lexical, physical) = preceding_close;
        if (lexical | shared_close) & *captured != *captured
          || (*captured == Live::EMPTY && physical != Live::EMPTY)
        {
          return false;
        }
      }
      Stmt::If(test, yes, no) => {
        *captured |= expression_captures(test) & slots;
        if !iteration_breaks_match(yes, slots, captured, shared_close, &nested_occupied)
          || !iteration_breaks_match(no, slots, captured, shared_close, &nested_occupied)
        {
          return false;
        }
      }
      Stmt::ElseIf(arms, tail) => {
        for (test, arm) in arms {
          *captured |= expression_captures(test) & slots;
          if !iteration_breaks_match(arm, slots, captured, shared_close, &nested_occupied) {
            return false;
          }
        }
        if !iteration_breaks_match(tail, slots, captured, shared_close, &nested_occupied) {
          return false;
        }
      }
      Stmt::Locals(locals, body, ..) => {
        // An earlier nested scope can use a slot before the enclosing
        // declaration for that slot begins.
        if *locals & (occupied | *captured) != Live::EMPTY
          || !iteration_breaks_match(
            body,
            slots & !*locals,
            captured,
            shared_close,
            &nested_occupied,
          )
        {
          return false;
        }
      }
      _ => *captured |= new_captures(stmt) & slots,
    }
    preceding_close = match stmt {
      Stmt::Close {
        slots: closed,
        kind: CloseKind::Break(lexical),
        ..
      } => (*lexical & slots, *closed & slots),
      Stmt::Close { slots: closed, .. } => (Live::EMPTY, *closed & slots),
      _ => (Live::EMPTY, Live::EMPTY),
    };
  }
  true
}

fn remove_implicit_break_closes(body: &mut Vec<Stmt>, bindings: Live) {
  for stmt in body.iter_mut() {
    match stmt {
      Stmt::Close {
        slots,
        kind: CloseKind::Break(lexical),
        ..
      } => {
        *slots &= !(*lexical & bindings);
        *lexical &= !bindings;
      }
      Stmt::If(_, yes, no) => {
        remove_implicit_break_closes(yes, bindings);
        remove_implicit_break_closes(no, bindings);
      }
      Stmt::ElseIf(arms, tail) => {
        for (_, arm) in arms {
          remove_implicit_break_closes(arm, bindings);
        }
        remove_implicit_break_closes(tail, bindings);
      }
      Stmt::Locals(slots, body, ..) => remove_implicit_break_closes(body, bindings & !*slots),
      _ => {}
    }
  }
}

// A forward-declared function can be written directly into its local
// (Lua 5.1) or created one slot above and then copied down (Lua 5.2 and 5.3).
fn closure_assignment_start(prefix: &[Stmt], register: usize) -> Option<usize> {
  let (last, before) = prefix.split_last()?;
  let closure = |stmt: &Stmt, dst| {
    matches!(stmt, Stmt::Set(to, from)
      if to.as_slice() == [Reg(dst)] && matches!(from.as_slice(), [Closure { base, .. }] if *base == dst))
  };
  if closure(last, register) {
    return Some(before.len());
  }
  (matches!(last, Stmt::Set(to, from)
    if to.as_slice() == [Reg(register)] && from.as_slice() == [Reg(register + 1)])
    && closure(before.last()?, register + 1))
  .then(|| before.len() - 1)
}

// Walk back from the first capture. Each declaration must reserve its
// slot before the closure assignment and share the same scope exit.
fn forward_closures(
  prefix: &[Stmt],
  base: usize,
  slots: Live,
  first: Option<usize>,
) -> Option<Vec<PreparedDeclarations>> {
  let end = base + slots.count();
  if slots == Live::EMPTY || slots != range(base, end) {
    return None;
  }
  let mut next = prefix.len();
  let mut groups = Vec::new();
  for reg in (base..end).rev() {
    let init = closure_assignment_start(&prefix[..next], reg)?.checked_sub(1)?;
    let Stmt::Set(to, from) = &prefix[init] else {
      return None;
    };
    if to.as_slice() != [Reg(reg)]
      || !matches!(from.as_slice(), [RetainedInitializer(x)] if matches!(x.as_ref(), Nil))
    {
      return None;
    }
    groups.push(PreparedDeclarations {
      start: init,
      end: init + 1,
      bindings: vec![bit(reg)],
      setup: vec![Stmt::Set(to.clone(), from.clone())],
    });
    next = init;
  }
  groups.reverse();
  first.is_none_or(|first| next == first).then_some(groups)
}

// A parallel assignment can read several fields of one block-local
// object. Its register then becomes the first operand of the declaration
// captured by a later closure. Fold the object's initializer before the
// captured binding reserves the same register.
fn prepare_field_source(
  prefix: &[Stmt],
  base: usize,
  captured: Live,
  open: Live,
  settings: &Simplification<'_>,
) -> Option<PreparedDeclarations> {
  let assignment = prefix.iter().rposition(
    |stmt| matches!(stmt, Stmt::Set(to, _) if to.first() == Some(&RetainedLocal(base))),
  )?;
  let Stmt::Set(to, from) = &prefix[assignment] else {
    return None;
  };
  let source = base + to.len();
  if to.len() < 2
    || to.len() != from.len()
    || !to
      .iter()
      .zip(base..)
      .all(|(target, r)| *target == RetainedLocal(r))
    || !captured.contains(source)
    || open.contains(source)
    || !from.iter().all(|value| match value {
      Field(table, key) if matches!(key.as_ref(), K(_)) => {
        matches!(table.as_ref(), Reg(r) | RetainedLocal(r) if *r == source)
      }
      _ => false,
    })
    || prefix.get(assignment + 1)?.local_initializer() != Some(bit(source))
  {
    return None;
  }
  let setup = &prefix[..assignment];
  if operand_frame_base(setup.last()?) != Some(source) {
    return None;
  }
  let mut group = prepare_adjacent_locals(
    setup,
    source..source + 1,
    true,
    Live::EMPTY,
    |_| bit(source),
    open,
    settings,
  )?;
  if group.end != assignment
    || before(&setup[group.start..], Live::EMPTY, Live::ALL) & !Live::below(source) != Live::EMPTY
  {
    return None;
  }
  group.setup.push(Stmt::Set(to.clone(), from.clone()));
  group.end += 1;
  Some(group)
}

fn split_nil_initializer_at_close(
  body: &mut Vec<Stmt>,
  close: usize,
  open: Live,
  settings: &Simplification<'_>,
) -> Option<(usize, Live)> {
  let (prefix, tail) = body.split_at_mut(close);
  let [Stmt::Close {
    base, slots, kind, ..
  }, ..] = tail
  else {
    return None;
  };
  let base = *base;
  let captured = scope_bindings(*slots, kind)?;
  let first_capture = prefix
    .iter()
    .position(|stmt| new_captures(stmt) & captured != Live::EMPTY)?;
  // An arm or nested scope may assign the declared variable before
  // the first closure reads it. Look through updates that keep its frame.
  let mut initializer = (0..first_capture).rfind(|&index| {
    let stmt = &prefix[index];
    // A result staged above the frame can update the earlier local.
    // A closure copy can instead be part of a forward declaration.
    let copies_result = matches!(stmt, Stmt::Set(_, values)
      if matches!(values.as_slice(), [Reg(source)]
        if index > 0 && prefix[index - 1].call_initializer().is_some_and(|regs| regs.contains(*source))));
    let update = matches!(
      stmt,
      Stmt::If(..) | Stmt::ElseIf(..) | Stmt::Locals(..) | Stmt::Call { .. }
    ) || copies_result || matches!(stmt, Stmt::Set(_, values) if matches!(values.as_slice(), [Field(..) | Call(..) | Method(..)]));
    stmt.free_registers().contains(base)
      && !(update && preserves_declaration_frame(stmt, bit(base), base + 1, false, true))
  })?;
  let source = prepare_field_source(&prefix[..first_capture], base, captured, open, settings);
  if let Some(group) = &source {
    initializer = group.start.checked_sub(1)?;
  }
  let forward = closure_assignment_start(&prefix[..=initializer], base)
    .and_then(|start| start.checked_sub(1))
    .filter(|&start| {
      matches!(&prefix[start], Stmt::Set(to, _) if to.last() == Some(&Reg(base)) && to.len() > 1)
    });
  let initializer = forward.unwrap_or(initializer);
  let Stmt::Set(targets, values) = &mut prefix[initializer] else {
    return None;
  };
  let [Reg(first), ..] = targets.as_slice() else {
    return None;
  };
  let [value] = values.as_mut_slice() else {
    return None;
  };
  let literal = match &*value {
    RetainedInitializer(literal) => literal.as_ref(),
    value => value,
  };
  if !matches!(literal, Nil)
    || base <= *first
    || base >= first + targets.len()
    || source
      .as_ref()
      .is_some_and(|group| group.bindings != [bit(first + targets.len())])
    || targets
      .iter()
      .enumerate()
      .any(|(i, expr)| expr != &Reg(first + i))
  {
    return None;
  }
  // Lua coalesces consecutive nil declarations even when the upper
  // bindings belong to the scope ended by this CLOSE.
  let index = base - first;
  let inner = targets.regroup().split_off(index);
  let bindings = range(base, base + inner.len());
  *value = RetainedInitializer(Box::new(Nil));
  let init = if forward.is_some() {
    RetainedInitializer(Box::new(Nil))
  } else {
    Nil
  };
  if let Some(group) = source {
    let object = Stmt::Locals(group.bindings[0], group.setup, LocalScopeEnd::BeforeReuse);
    body.splice(group.start..group.end, [object]);
  }
  body.insert(initializer + 1, Stmt::assign(inner, vec![init]));
  Some((initializer + 1, bindings))
}

// A single LOADNIL can straddle a block boundary. Lua 5.1 can omit
// the instruction altogether. Try the private part as one declaration
// and keep the original body unless the close actually binds it.
fn scope_entry_close(
  body: &mut Vec<Stmt>,
  incoming: Live,
  implicit: Live,
  settings: &Simplification<'_>,
) {
  let readable = settings.optimization == OptimizationLevel::Readable;
  // Explicit roundtrip declarations are split by scope_closes.
  let explicit = body.first().filter(|_| readable).and_then(nil_bindings);
  let entry = explicit.unwrap_or(implicit);
  if entry == Live::EMPTY || entry & incoming != Live::EMPTY {
    return;
  }
  let Some((close, base)) = body.iter().enumerate().find_map(|(i, stmt)| match stmt {
    Stmt::Close { base, kind, .. }
      if entry.contains(*base)
        && (if readable {
          matches!(kind, CloseKind::Scope(_))
        } else {
          i + 1 < body.len() || matches!(kind, CloseKind::ReturnJoin)
        }) =>
    {
      Some((i, *base))
    }
    _ => None,
  }) else {
    return;
  };
  let slots = entry & !Live::below(base);
  // Other readable scopes can wait until operands have been folded.
  // Here the original nil group is needed to distinguish an update
  // to a captured local from the start of a new binding.
  if readable
    && (slots.count() < 2
      || close == 0
      || Stmt::any_in(&body[..close], |s| {
        matches!(s, Stmt::Goto { .. } | Stmt::Label(_) | Stmt::Close { .. })
      }))
  {
    return;
  }
  let start = match (explicit, body.first()) {
    (Some(_), Some(Stmt::Set(to, _))) => to.range().map(|pc| pc.end),
    _ => Some(0),
  };
  let nil = |locals: Live| {
    let value = if readable {
      Nil
    } else {
      RetainedInitializer(Box::new(Nil))
    };
    let mut declaration = Stmt::assign(locals.iter().map(Reg).collect(), vec![value]);
    if let Stmt::Set(to, _) = &mut declaration {
      to.declaration = start;
    }
    declaration
  };
  let original = if explicit.is_some() {
    Some(std::mem::replace(&mut body[0], nil(slots)))
  } else {
    body.insert(0, nil(slots));
    None
  };
  let plan = analyze_close_scope(
    body,
    close + usize::from(original.is_none()),
    Some((0, slots)),
    incoming,
    ClosePosition::Function,
    settings,
  );
  if let Some(plan) = plan.filter(|p| {
    p.start == 0
      && (!readable || p.prepared.is_none() && p.declarations == [(0, slots)] && p.slots != slots)
  }) {
    plan.apply(body, settings.optimization);
    if readable && entry != slots {
      body.insert(0, nil(entry & !slots));
    }
  } else if let Some(restore) = original {
    body[0] = restore;
  } else {
    body.remove(0);
  }
}

// Explicit closes can belong to a local block whose enclosing arm or loop
// continues. Only recover a block when its initializer and uses are private.
fn scope_closes(
  body: &mut Vec<Stmt>,
  open: Live,
  position: ClosePosition,
  settings: &Simplification<'_>,
) {
  let branch_end = matches!(position, ClosePosition::BranchEnd);
  // A closure passed to a call may capture the lower binding.
  // Fold the operands before locating a higher binding in the same
  // frame. A loop can hold the captures on its own lexical exit.
  if settings.optimization == OptimizationLevel::Readable
    && (branch_end || matches!(position, ClosePosition::Iteration(_)))
    && matches!(
      body.as_slice(),
      [.., Stmt::Return { .. }, Stmt::Close { .. }]
    )
    && (captures(body) & !open).count() > 1
  {
    let settings = Simplification {
      cells: settings.cells | open,
      ..*settings
    };
    fold_captured_calls(body, Live::EMPTY, Live::ALL, &settings);
  }
  let mut next = if branch_end {
    body.len().saturating_sub(1)
  } else {
    0
  };
  while let Some(offset) = body[next..]
    .iter()
    .position(|stmt| matches!(stmt, Stmt::Close { .. }))
  {
    let mut close = next + offset;
    next = close + 1;
    if next == body.len()
      && matches!(position, ClosePosition::BeforeEnd | ClosePosition::Function)
      && !matches!(
        body[close],
        Stmt::Close {
          kind: CloseKind::ReturnJoin,
          ..
        }
      )
    {
      break;
    }
    let suffix = body.len() - close;
    let nil_prefix = (settings.optimization == OptimizationLevel::Roundtrip)
      .then(|| split_nil_initializer_at_close(body, close, open, settings))
      .flatten();
    if nil_prefix.is_some() {
      close = body.len() - suffix;
      next = close + 1;
    }
    // After a return, the CLOSE marks a lexical boundary. Find the
    // original declarations before simplifying writes to their slots.
    let layout;
    let declarations = if close > 0 && matches!(body[close - 1], Stmt::Return { .. }) {
      layout = Simplification {
        optimization: OptimizationLevel::Roundtrip,
        ..*settings
      };
      &layout
    } else {
      settings
    };
    if let Some(plan) = analyze_close_scope(body, close, nil_prefix, open, position, declarations) {
      if matches!(position, ClosePosition::Function)
        && settings.optimization == OptimizationLevel::Readable
        && !plan.can_enclose(body)
      {
        continue;
      }
      next = plan.start + 1;
      plan.apply(body, settings.optimization);
    }
  }
}

fn copy_source(statement: &Stmt) -> Option<usize> {
  let Stmt::Set(_, values) = statement else {
    return None;
  };
  match values.as_slice() {
    [Reg(r) | RetainedLocal(r)] => Some(*r),
    _ => None,
  }
}

// An assignment to an existing local can copy the result of NEWTABLE
// down from a higher temporary. Its field values can use yet higher
// registers before the copy. Stop at another producer or a branch.
fn copied_table(prefix: &[Stmt], update: &Stmt, end: usize) -> bool {
  let Some(src) = copy_source(update).filter(|r| *r >= end) else {
    return false;
  };
  for stmt in prefix.iter().rev() {
    match stmt {
      Stmt::Set(to, _) => {
        if to
          .iter()
          .any(|t| matches!(t, Reg(r) | RetainedLocal(r) if *r == src))
        {
          return stmt.table_destination() == Some(src);
        }
      }
      Stmt::List(..) => {}
      _ => break,
    }
  }
  false
}

// A call can reserve a captured binding even when its result is
// overwritten without a read. The callee and arguments need not have
// been folded into the call yet.
fn captured_call_start(prefix: &[Stmt], last: usize, slot: usize) -> Option<usize> {
  if prefix[last].call_initializer() == Some(bit(slot)) {
    return Some(last);
  }
  let Stmt::Set(to, values) = &prefix[last] else {
    return None;
  };
  let ([Reg(dst)], [Call(callee, _, base)]) = (to.as_slice(), values.as_slice()) else {
    return None;
  };
  if *dst != slot || *base != slot || !matches!(callee.as_ref(), Reg(r) if *r == slot) {
    return None;
  }
  let start = prefix[..last]
    .iter()
    .rposition(|s| !matches!(s, Stmt::Set(..)) || s.free_registers().contains(slot))?;
  (prefix[start].local_initializer() == Some(bit(slot))).then_some(start)
}

struct CloseScopePlan {
  start: usize,
  close: usize,
  slots: Live,
  leading: Option<(usize, Live)>,
  declarations: Vec<(usize, Live)>,
  prepared: Option<Vec<PreparedDeclarations>>,
  in_iteration: bool,
}

fn analyze_close_scope(
  body: &[Stmt],
  close: usize,
  nil_prefix: Option<(usize, Live)>,
  open: Live,
  position: ClosePosition,
  settings: &Simplification<'_>,
) -> Option<CloseScopePlan> {
  // A break before the declaration cannot read its private slot.
  let on_break = match position {
    ClosePosition::Iteration(scope) => scope.on_break,
    _ => Live::ALL,
  };
  let in_iteration = matches!(position, ClosePosition::Iteration(..));
  let branch_end = matches!(position, ClosePosition::BranchEnd);
  let (prefix, rest) = body.split_at(close);
  let [Stmt::Close {
    slots,
    base,
    live_after,
    kind,
    ..
  }, ..] = rest
  else {
    unreachable!()
  };
  let lexical = match kind {
    CloseKind::Scope(lexical) => *lexical,
    CloseKind::ReturnJoin => Live::EMPTY,
    CloseKind::Break(_) => return None,
  };
  let slots = if lexical == Live::EMPTY {
    *slots
  } else {
    *slots | (lexical & captures(prefix))
  };
  let nested = prefix.iter().fold(open, |registers, stmt| {
    registers | crate::ir::explicit_closes(stmt, in_iteration)
  });
  // A later CLOSE in the enclosing scope may still list these slots as
  // potential captures. Only live register values can cross this boundary.
  let outside = nested | before(prefix, Live::EMPTY, on_break) | *live_after;
  if slots == Live::EMPTY || slots & outside != Live::EMPTY {
    return None;
  }
  let slots_end = (0..256).rfind(|&slot| slots.contains(slot)).unwrap() + 1;
  let Some(capture) = prefix
    .iter()
    .position(|stmt| new_captures(stmt) & slots != Live::EMPTY)
  else {
    return None;
  };
  // Earlier operands can reuse the same register before the binding starts.
  let initializers = &prefix[..capture];
  let single = || {
    // TBC belongs to the declaration itself. Its slot can be above
    // the CLOSE base if an ordinary local starts the same block.
    if matches!(&prefix[capture], Stmt::Set(lhs, _)
      if lhs.closing_slot().is_some_and(|r| r >= *base && slots == bit(r)))
      && prefix[capture].local_initializer() == Some(slots)
    {
      return Some((capture, vec![slots]));
    }
    if settings.optimization == OptimizationLevel::Roundtrip
      && recursive_declaration(
        &prefix[capture],
        initializers,
        slots & new_captures(&prefix[capture]),
      )
      .is_some()
    {
      return None;
    }
    let latest = initializers
      .iter()
      .rposition(|stmt| stmt.local_initializer() == Some(slots))?;
    // A call can consume a table or an earlier result and then replace
    // it with a MOVE from a higher slot. This updates the binding whose
    // storage the call left intact.
    let preserves = |stmt: &Stmt| {
      preserves_declaration_frame(stmt, slots, slots_end, false, settings.try_capture_scopes)
    };
    if slots.count() == 1 && copied_table(&initializers[..latest], &prefix[latest], slots_end) {
      if let Some(start) = initializers[..latest]
        .iter()
        .rposition(|stmt| {
          // An intervening copy from a lower local can replace the
          // value without changing where the binding was declared.
          let update = stmt.local_initializer() == Some(slots)
            && copy_source(stmt).is_some_and(|src| src < slots_end - 1);
          !(preserves(stmt) || update)
        })
        .and_then(|last| captured_call_start(initializers, last, slots_end - 1))
      {
        return Some((start, vec![slots]));
      }
    }
    if settings.optimization == OptimizationLevel::Roundtrip
      && slots.count() == 1
      && (preserves(&prefix[latest]) || direct_local_update(&prefix[latest], slots))
    {
      if let Some(first) = initializers[..latest]
        .iter()
        .rposition(|stmt| !preserves(stmt))
      {
        if (prefix[first].table_destination() == Some(slots_end - 1)
          // A literal can begin a fresh declaration after a temporary
          // call result has been moved into an unrelated lower binding.
          || prefix[first].call_initializer() == Some(slots) && preserves(&prefix[latest]))
          && initializers[first + 1..latest]
            .iter()
            .any(|stmt| stmt.free_registers() & slots != Live::EMPTY)
        {
          return Some((first, vec![slots]));
        }
      }
    }
    // A group initialized in one instruction can be unrelated to
    // the slots later closed together. A new frame through those
    // slots requires reconstructing the separate declarations.
    if settings.optimization == OptimizationLevel::Roundtrip
      && slots.count() > 1
      && !initializers[latest + 1..].iter().all(preserves)
    {
      return None;
    }
    Some(latest)
      .filter(|&start| {
        // The field lookup and receiver copy come from one SELF.
        // Let declaration recovery fold the complete method call before
        // opening the scope of its captured result.
        start
          .checked_sub(1)
          .and_then(|i| method_lookup_base(&initializers[i..]))
          .is_none_or(|slot| slots != bit(slot))
      })
      .filter(|&start| {
        settings.optimization != OptimizationLevel::Roundtrip || !preserves(&prefix[start])
      })
      .filter(|&start| {
        !branch_end
          || prefix[start].table_destination().is_some_and(|slot| slots == bit(slot))
          // A discarded call can prepare operands in the slot that
          // the branch subsequently declares as a captured local.
          || start.checked_sub(1).is_some_and(|prior| {
            matches!(&prefix[prior], Stmt::Call { base, .. } if slots == bit(*base))
          })
      })
      .map(|index| (index, vec![slots]))
  };
  // The first nil declaration is sometimes a separate instruction and
  // sometimes the upper part of a merged LOADNIL.
  let mut prepared = forward_closures(
    initializers,
    *base,
    slots,
    nil_prefix.map(|(first, _)| first),
  );
  // If a captured nil is read before its next write, that write
  // updates the active group. The other slots can be uncaptured
  // while still determining where call operands are staged.
  let group = nil_prefix.filter(|&(index, bindings)| {
    if index >= capture
      || bindings & slots != slots
      || bindings & outside != Live::EMPTY
      || bindings == slots
    {
      return false;
    }
    let updates = &initializers[index + 1..];
    let top = *base + bindings.count();
    before(updates, Live::EMPTY, Live::ALL) & slots != Live::EMPTY
      && updates
        .iter()
        .all(|stmt| preserves_declaration_frame(stmt, bindings, top, false, true))
  });
  // A merged LOADNIL can also include later, uncaptured locals. Keep
  // siblings together when every intervening write preserves their frame.
  let earliest = (in_iteration || matches!(position, ClosePosition::Function))
    .then(|| earlier_declaration(initializers, *base, outside))
    .flatten();
  let first = earliest.filter(|&(_, bindings)| slots & bindings == slots);
  let start = prepared
    .as_ref()
    .map(|groups| (groups[0].start, Vec::new()))
    .or_else(|| first.map(|(index, bindings)| (index, vec![bindings])))
    .or_else(|| group.map(|(index, bindings)| (index, vec![bindings])))
    .or_else(|| slots.contains(*base).then(single).flatten());
  let start = start.or_else(|| {
    // An adjacent group of captures can stand alone when it begins at
    // the close base. A lower initializer can belong to the same block.
    (matches!(position, ClosePosition::Function)
      && slots.contains(*base)
      && new_captures(&prefix[capture]) & slots == slots
      && earliest.is_none())
    .then(|| adjacent_close_locals(initializers, slots, outside))
    .flatten()
    .filter(|(start, declarations)| start + declarations.len() == capture)
  });
  let start = start
    .or_else(|| {
      if !in_iteration
        && earliest.is_none()
        && settings.optimization != OptimizationLevel::Roundtrip
      {
        return None;
      }
      let groups =
        prepare_close_declarations(prefix, *base, slots, outside, open, on_break, settings)?;
      let start = groups.first()?.start;
      prepared = Some(groups);
      Some((start, Vec::new()))
    })
    .or_else(single);
  // A closure in a loop can capture only part of a multi-result call.
  // Keep the declaration intact when all of its results belong to this
  // iteration, including the uncaptured result below the first capture.
  let (start, declarations) = start.or_else(|| {
    if !in_iteration {
      return None;
    }
    let index = initializers.iter().rposition(|stmt| {
      stmt
        .local_initializer()
        .is_some_and(|locals| locals & slots != Live::EMPTY)
    })?;
    let results = initializers[index].call_initializer()?;
    (results.count() > 1
      && results & slots == slots
      && results & (outside | Live::below(*base)) == Live::EMPTY)
      .then_some((index, vec![results]))
  })?;
  // A coalesced nil write can declare an uncaptured local below the
  // captured bindings. Its scope still starts at the original CLOSE base.
  let leading = nil_prefix.filter(|&(index, bindings)| {
    index < start
      && bindings & (slots | outside) == Live::EMPTY
      && prefix[index + 1..start]
        .iter()
        .all(|stmt| matches!(stmt, Stmt::Locals(.., LocalScopeEnd::BeforeReuse)))
  });
  let leading = leading.map(|(index, bindings)| (start - index, bindings));
  let start = start - leading.map_or(0, |(width, _)| width);
  // Wrapping a still-unresolved close would move it into a nested block
  // and force unrelated captured locals into heap cells. The enclosing
  // return already closes these bindings.
  if matches!(kind, CloseKind::ReturnJoin)
    && prefix[start..]
      .iter()
      .any(|stmt| matches!(stmt, Stmt::Close { .. }))
  {
    return None;
  }
  let leaves_scope = if in_iteration {
    let mut captured = Live::EMPTY;
    let occupied_at = |index| {
      prepared
        .as_ref()
        .filter(|groups| groups.len() > 1)
        .map_or(slots, |groups| {
          groups
            .iter()
            .take_while(|group| group.start <= start + index)
            .flat_map(|group| group.bindings.iter())
            .fold(Live::EMPTY, |active, bindings| active | *bindings)
        })
    };
    let shared = match position {
      ClosePosition::Iteration(scope) => scope.shared_close,
      _ => Live::EMPTY,
    };
    iteration_breaks_match(&prefix[start..], slots, &mut captured, shared, &occupied_at)
  } else {
    !crate::ir::has_free_break(&prefix[start..])
  };
  if captures(&prefix[capture..]) & slots != slots || !leaves_scope {
    return None;
  }
  Some(CloseScopePlan {
    start,
    close,
    slots,
    leading,
    declarations: declarations.into_iter().enumerate().collect(),
    prepared,
    in_iteration,
  })
}

// A guard and a later captured local can use the same register.
// The guard's result dies on both edges. The arm opening an upvalue
// must provide its own initializer before any use of that register.
fn scope_guarded_captures(local: &mut [Stmt], declarations: &mut Vec<(usize, Live)>) {
  let Some((Stmt::If(test, yes, no), prefix)) = local.split_last_mut() else {
    return;
  };
  let prepared = test.prepared_inputs();
  let Some(index) = declarations
    .iter()
    .position(|(_, bindings)| *bindings & prepared != Live::EMPTY)
  else {
    return;
  };
  let (offset, first) = declarations[index];
  let Some(base) = first.iter().next() else {
    return;
  };
  let moved = &declarations[index..];
  let slots = moved
    .iter()
    .fold(Live::EMPTY, |live, &(_, slots)| live | slots);
  if offset >= prefix.len()
    || !prefix[offset..].iter().all(|s| {
      matches!(s, Stmt::Set(to, _) if to.attributes.is_empty() && !to.declares_globals
        && matches!(to.as_slice(), [Reg(r)] if *r >= base))
    })
    || captures(&prefix[offset..]) != Live::EMPTY
    || expression_captures(test) & slots != Live::EMPTY
    || test.retains_write()
  {
    return;
  }
  let opens = |arm: &[Stmt]| {
    if before(arm, Live::EMPTY, Live::ALL) & slots != Live::EMPTY {
      return None;
    }
    let open = captures(arm) & slots;
    if open == Live::EMPTY {
      return Some(false);
    }
    let initializers = arm.get(..moved.len())?;
    let fresh = initializers.iter().zip(moved).all(|(stmt, (_, bindings))| {
      matches!(stmt, Stmt::Set(to, _) if to.attributes.is_empty() && !to.declares_globals)
        && stmt.local_initializer() == Some(*bindings)
    });
    // A transfer with its own closing boundary already owns the
    // lifetime of these slots. Keep that scope intact.
    (open == slots
      && fresh
      && !Stmt::any_in(arm, |s| {
        matches!(s, Stmt::Label(_)) || matches!(s, Stmt::Goto { site, .. } if site.scope.is_some())
      }))
    .then_some(true)
  };
  let (Some(then_opens), Some(else_opens)) = (opens(yes), opens(no)) else {
    return;
  };
  if !then_opens && !else_opens {
    return;
  }
  for (arm, captured) in [(yes, then_opens), (no, else_opens)] {
    if captured {
      for (i, &(_, bindings)) in moved.iter().enumerate().rev() {
        let suffix = arm.split_off(i);
        arm.push(Stmt::Locals(bindings, suffix, LocalScopeEnd::Inferred));
      }
    }
  }
  declarations.truncate(index);
}

impl CloseScopePlan {
  // A late scope may only hide its private writes. Moving a temporary
  // or a neighbouring local inside the block would force an unrelated
  // declaration before it. Keep explicit jumps on their original side.
  fn can_enclose(&self, body: &[Stmt]) -> bool {
    let Stmt::Close {
      base,
      kind: CloseKind::Scope(_),
      ..
    } = &body[self.close]
    else {
      return false;
    };
    let inner = &body[self.start..self.close];
    let allowed = Live::below(*base) | self.slots;
    self.prepared.is_none()
      && inner
        .iter()
        .all(|stmt| stmt.free_registers() & !allowed == Live::EMPTY)
      && !Stmt::any_in(inner, |stmt| {
        matches!(
          stmt,
          Stmt::Close { .. } | Stmt::Goto { .. } | Stmt::Label(_)
        )
      })
  }

  fn apply(self, body: &mut Vec<Stmt>, optimization: OptimizationLevel) {
    let Self {
      start,
      close,
      slots,
      leading,
      declarations,
      prepared,
      in_iteration,
    } = self;
    let mut local: Vec<_> = body.drain(start..close).collect();
    let mut declarations = declarations;
    if let Some((width, bindings)) = leading {
      for (offset, _) in &mut declarations {
        *offset += width;
      }
      declarations.insert(0, (0, bindings));
    }
    let shares_close = in_iteration || prepared.is_some() || leading.is_some();
    if let Some(groups) = prepared {
      let mut original = local.into_iter();
      let mut cursor = start;
      local = Vec::new();
      for group in groups {
        local.extend(original.by_ref().take(group.start - cursor));
        let offset = local.len();
        declarations.extend(
          group
            .bindings
            .into_iter()
            .enumerate()
            .map(|(i, slots)| (offset + i, slots)),
        );
        let length = group.end - group.start;
        drop(original.by_ref().nth(length - 1));
        local.extend(group.setup);
        cursor = group.end;
      }
      local.extend(original);
    }
    if in_iteration {
      remove_implicit_break_closes(&mut local, slots);
    }
    if optimization == OptimizationLevel::Readable {
      scope_guarded_captures(&mut local, &mut declarations);
      if declarations.is_empty() {
        body.splice(start..=start, local);
        return;
      }
    }
    for (index, &(offset, bindings)) in declarations.iter().enumerate().rev() {
      // An initializer can assign a closure to a forward declaration
      // immediately before its first capture. Start its scope at the nil
      // write to avoid redeclaring the same register.
      let offset = if optimization == OptimizationLevel::Roundtrip
        && offset > 0
        && nil_bindings(&local[offset - 1]) == Some(bindings)
        && matches!(local.get(offset), Some(Stmt::Set(to, values))
          if matches!((to.as_slice(), values.as_slice()),
            ([Reg(slot)], [Closure { .. }]) if bindings == bit(*slot)))
      {
        offset - 1
      } else {
        offset
      };
      let mut suffix = local.split_off(offset);
      let end = if shares_close && index + 1 < declarations.len() {
        LocalScopeEnd::Shared
      } else {
        LocalScopeEnd::Inferred
      };
      if optimization == OptimizationLevel::Roundtrip
        && end == LocalScopeEnd::Shared
        && suffix.first().and_then(Stmt::local_initializer) == Some(bindings)
      {
        // An uncaptured binding can still occupy a slot below another
        // declaration sharing the same close.
        if let Some(Stmt::Set(_, values)) = suffix.first_mut() {
          if let [value @ (K(_) | Bool(_) | Nil)] = values.as_mut_slice() {
            *value = RetainedInitializer(Box::new(std::mem::replace(value, Nil)));
          }
        }
      }
      local.push(Stmt::Locals(bindings, suffix, end));
    }
    body[start] = local.pop().unwrap();
  }
}

fn scope_branch(
  body: &mut Vec<Stmt>,
  open: Live,
  iteration: Option<IterationScope>,
  settings: &Simplification<'_>,
) {
  if let Some(scope) = iteration {
    narrow_arm_base(body);
    scope_closes(
      body,
      open | scope.reserved,
      ClosePosition::Iteration(scope),
      settings,
    );
  } else {
    scope_closes(body, open, ClosePosition::BeforeEnd, settings);
    scope_closes(body, open, ClosePosition::BranchEnd, settings);
  }
  let Some((
    Stmt::Close {
      slots,
      base,
      live_after,
      kind,
      ..
    },
    prefix,
  )) = body.split_last()
  else {
    return;
  };
  if matches!(kind, CloseKind::ReturnJoin) {
    body.pop();
    return;
  }
  // A branch-local binding starts unobserved, is assigned before use,
  // and has no outgoing register value at the join.
  let nested = prefix
    .iter()
    .fold(Live::EMPTY, |m, s| m | crate::ir::closed_slots(s));
  let outside = open | *live_after | nested | before(prefix, Live::EMPTY, Live::ALL);
  let mut private = *slots & !outside;
  if private == Live::EMPTY || crate::ir::has_free_break(prefix) {
    return;
  }
  if settings.optimization == OptimizationLevel::Roundtrip {
    if let Some(initializer @ Stmt::Set(_, values)) = prefix.first() {
      if matches!(values.as_slice(), [RetainedInitializer(value)] if matches!(value.as_ref(), Nil))
      {
        if let Some(group) = initializer.local_initializer() {
          // The nil declaration starts at the close base and includes
          // uncaptured locals that share this scope.
          if group == range(*base, *base + group.count())
            && group & outside == Live::EMPTY
            && private & !group == Live::EMPTY
          {
            private = group;
          }
        }
      }
    }
  }
  let Some(Stmt::Close { slots, .. }) = body.last_mut() else {
    unreachable!()
  };
  *slots &= !private;
  if *slots == Live::EMPTY {
    body.pop();
  }
  let scoped = std::mem::take(body);
  body.push(Stmt::locals(private, scoped));
}

pub(crate) fn restore_retained_initializers(body: &mut [Stmt]) {
  for stmt in body {
    match stmt {
      Stmt::Set(_, values) => {
        for value in values {
          if let RetainedInitializer(inner) = value {
            *value = std::mem::replace(inner.as_mut(), Nil);
          }
        }
      }
      Stmt::Locals(_, block, ..)
      | Stmt::For(_, _, block, _)
      | Stmt::Each(_, _, _, block, _)
      | Stmt::Repeat(block, ..) => restore_retained_initializers(block),
      Stmt::If(_, first, second) | Stmt::While(first, _, second, ..) => {
        restore_retained_initializers(first);
        restore_retained_initializers(second);
      }
      Stmt::ElseIf(arms, tail) => {
        for (_, arm) in arms {
          restore_retained_initializers(arm);
        }
        restore_retained_initializers(tail);
      }
      _ => {}
    }
  }
}

fn adjacent_scope_start(body: &[Stmt], index: usize, base: usize, live: Live) -> Option<usize> {
  let slot = bit(base);
  match &body[index] {
    stmt if stmt.table_destination() == Some(base) && stmt.local_initializer() == Some(slot) => {
      Some(index)
    }
    Stmt::Set(_, from)
      if body[index].local_initializer() == Some(slot)
        && matches!(from.as_slice(), [Binary("and" | "or", ..)]) =>
    {
      Some(index)
    }
    Stmt::If(test, ..) if choice_tests_register(test, base) => {
      index.checked_sub(1).filter(|&start| {
        body[start].local_initializer() == Some(slot)
          && matches!(&body[start], Stmt::Set(_, values)
        if matches!(values.as_slice(), [Call(..) | Method(..) | Field(..)]))
      })
    }
    Stmt::Call {
      base: call,
      expression,
    } if *call > base && expression.reads().contains(base) => {
      index.checked_sub(1).filter(|&start| {
        body[start].local_initializer() == Some(slot)
          && matches!(&body[start], Stmt::Set(_, values)
          if matches!(values.as_slice(), [Call(_, _, initial) | Method(_, _, _, initial)]
            if *initial == base))
      })
    }
    Stmt::Set(targets, _)
      if live & !Live::below(base) == Live::EMPTY
        && matches!(targets.as_slice(), [Field(receiver, _)]
        if matches!(&**receiver, Reg(r) | RetainedLocal(r) if *r == base)) =>
    {
      // Constructor writes have already folded into the initializer.
      // A separate store can be the final use of a block-local table.
      body[..index]
        .iter()
        .rposition(|stmt| {
          !matches!(stmt, Stmt::Set(..) | Stmt::Call { .. })
            || !live_in(stmt, slot, Live::EMPTY).contains(base)
        })
        .filter(|&start| {
          body[start].table_destination() == Some(base)
            && body[start].local_initializer() == Some(slot)
            && captures(&body[start..=index]) & !Live::below(base) == Live::EMPTY
            && before(&body[start..=index], Live::EMPTY, Live::EMPTY) & !Live::below(base)
              == Live::EMPTY
        })
    }
    _ => None,
  }
}

pub(super) fn scope_before_slot_reuse(body: &mut Vec<Stmt>, occupied: Live) {
  let mut earlier = occupied;
  let occupied_before: Vec<_> = body
    .iter()
    .map(|stmt| {
      let prior = earlier;
      earlier |= stmt.free_registers();
      prior
    })
    .collect();
  let mut live = Live::EMPTY;
  let mut next_base = None;
  let mut index = body.len();
  while index > 0 {
    index -= 1;
    if let Some(base) = next_base {
      let slot = bit(base);
      let start = adjacent_scope_start(body, index, base, live);
      if let Some(start) =
        start.filter(|&start| (occupied_before[start] | live) & slot == Live::EMPTY)
      {
        let scope = body.drain(start..=index).collect();
        body.insert(start, Stmt::locals(slot, scope));
        index = start;
      }
    }
    let stmt = &body[index];
    live = live_in(stmt, live, Live::ALL);
    next_base = operand_frame_base(stmt);
  }
}

// A for loop's three hidden controls start above its enclosing locals.
// A later loop with a lower base can reuse a suffix of those local slots.
pub(super) fn scope_reused_loop_slots(body: &mut Vec<Stmt>, occupied: Live) {
  let loops: Vec<_> = body
    .iter()
    .enumerate()
    .filter_map(|(index, stmt)| match stmt {
      Stmt::For(.., frame) | Stmt::Each(.., frame) => Some((index, frame.base)),
      _ => None,
    })
    .collect();
  if !loops.windows(2).any(|pair| pair[0].1 > pair[1].1) {
    return;
  }
  let mut live = Live::EMPTY;
  let mut live_at = vec![Live::EMPTY; body.len()];
  for (stmt, entry) in body.iter().zip(&mut live_at).rev() {
    live = live_in(stmt, live, Live::ALL);
    *entry = live;
  }
  let mut scopes = Vec::new();
  let mut last_end = 0;
  for pair in loops.windows(2) {
    let (previous, old_base) = pair[0];
    let (mut end, mut base) = pair[1];
    // A call producing a new local immediately after the loop can
    // already reuse slots that a later loop reserves for its inputs.
    if let Stmt::Set(targets, values) = &body[previous + 1] {
      if let ([Reg(result)], [Call(_, _, call) | Method(_, _, _, call)]) =
        (targets.as_slice(), values.as_slice())
      {
        if result == call && *call < base {
          end = previous + 1;
          base = *call;
        }
      }
    }
    if base >= old_base {
      continue;
    }
    // A scalar write to an outer local does not need the reclaimed slots.
    while end > previous + 1
      && matches!(&body[end - 1], Stmt::Set(to, from)
        if matches!((to.as_slice(), from.as_slice()), ([Reg(dst)], [Bool(_) | Nil | K(_)]) if *dst < base))
    {
      end -= 1;
    }
    if (occupied | live_at[end]) & range(base, old_base) != Live::EMPTY {
      continue;
    }
    // Each reclaimed slot must first be used by its own initializer, in
    // register order. Keep any intervening effects in their original order.
    let mut next = base;
    let mut declarations = Vec::new();
    for (index, stmt) in body[..previous].iter().enumerate() {
      let used = stmt.free_registers() & range(next, old_base);
      if used == Live::EMPTY {
        continue;
      }
      let Stmt::Set(targets, _) = stmt else { break };
      let limit = next + targets.len();
      let locals = range(next, limit);
      if index < last_end
        || limit > old_base
        || used != locals
        || stmt.local_initializer() != Some(locals)
        || !targets
          .iter()
          .zip(next..limit)
          .all(|(target, register)| matches!(target, Reg(slot) if *slot == register))
      {
        break;
      }
      declarations.push((index, locals));
      next = limit;
      if next == old_base {
        // A lower allocation has already released these slots before
        // the loop. The earlier declarations belong to a different scope.
        if body[declarations[0].0..end]
          .iter()
          .any(|stmt| operand_frame_base(stmt).is_some_and(|at| at < base))
        {
          break;
        }
        scopes.push((end, declarations));
        last_end = end;
        break;
      }
    }
  }
  for (end, declarations) in scopes.into_iter().rev() {
    let start = declarations[0].0;
    let mut span: Vec<_> = body.drain(start..end).collect();
    for (index, slots) in declarations.into_iter().rev() {
      let scope = span.split_off(index - start);
      span.push(Stmt::locals(slots, scope));
    }
    body.splice(start..start, span);
  }
}

#[test]
fn a_lower_call_frame_separates_the_declarations_of_successive_loops() {
  let numeric_loop = |base| {
    Stmt::For(
      base + 3,
      vec![K(0), K(1), K(0)],
      vec![],
      Box::new(IterationCaptures {
        body_start: 0,
        base,
        label: None,
        shared_close: Live::EMPTY,
        lexical: Live::EMPTY,
        carried: Live::EMPTY,
        reusable: Live::EMPTY,
        live_at_exit: Live::EMPTY,
      }),
    )
  };
  for base in [0, 2] {
    let mut body = vec![
      Stmt::assign(vec![Reg(0)], vec![K(0)]),
      Stmt::assign(vec![Reg(1)], vec![K(1)]),
      numeric_loop(2),
      Stmt::Call {
        base,
        expression: Call(Box::new(Global(2)), vec![], base),
      },
      numeric_loop(1),
    ];
    scope_reused_loop_slots(&mut body, Live::EMPTY);
    // A call above both locals preserves the frame of the first loop.
    assert_eq!(matches!(body[1], Stmt::Locals(..)), base == 2);
  }
}

// End the whole private frame at CLOSE. Keeping a neighbouring local
// alive after the closure escapes can keep a weak table entry alive too.
fn close_private_frame(body: &[Stmt], close: usize, reserved: Live) -> Option<CloseScopePlan> {
  let Stmt::Close {
    slots,
    base,
    live_after,
    kind: CloseKind::Scope(_),
    ..
  } = &body[close]
  else {
    return None;
  };
  let prefix = &body[..close];
  let above = !Live::below(*base);
  if *slots == Live::EMPTY || *slots & above != *slots {
    return None;
  }
  let start = prefix
    .iter()
    .position(|s| s.free_registers() & above != Live::EMPTY)?;
  let inner = &prefix[start..];
  let mut frame = Live::EMPTY;
  let mut frontier = *base;
  let mut declarations = Vec::new();
  // A side effect between initializers must stay at its original position.
  // Require every new slot to start with a private write at the frontier.
  for (at, stmt) in inner.iter().enumerate() {
    let fresh = stmt.free_registers() & above & !frame;
    if fresh == Live::EMPTY {
      continue;
    }
    // Earlier expression folds can leave holes in the slot sequence.
    let next = fresh.iter().next()?;
    if next < frontier
      || fresh & (*live_after | reserved) != Live::EMPTY
      || fresh != range(next, next + fresh.count())
      || stmt.local_initializer() != Some(fresh)
      || matches!(stmt, Stmt::Set(_, values)
        if matches!(values.as_slice(), [Call(.., base) | Method(.., base)] if *base > next))
    {
      return None;
    }
    declarations.push((at, fresh));
    frame |= fresh;
    frontier = next + fresh.count();
  }
  if (*slots & captures(inner)) != *slots
    || before(inner, Live::EMPTY, Live::ALL) & frame != Live::EMPTY
    || crate::ir::has_free_break(inner)
  {
    return None;
  }
  let plan = CloseScopePlan {
    start,
    close,
    slots: frame,
    leading: None,
    declarations,
    prepared: None,
    in_iteration: false,
  };
  plan.can_enclose(body).then_some(plan)
}

pub(super) fn finish_function_closes(body: &mut Vec<Stmt>, settings: &Simplification<'_>) {
  if body.iter().any(|s| matches!(s, Stmt::Close { .. })) {
    if settings.optimization == OptimizationLevel::Readable {
      let mut index = 0;
      while index + 1 < body.len() {
        if let Some(plan) = close_private_frame(body, index, settings.cells | settings.parameters) {
          index = plan.start;
          plan.apply(body, settings.optimization);
        }
        index += 1;
      }
    }
    let mut later = settings.cells;
    for stmt in body.iter_mut().rev() {
      if let Stmt::Close { slots, .. } = stmt {
        *slots &= later;
      } else {
        later |= stmt.free_registers();
      }
    }
    body.retain(|s| !matches!(s, Stmt::Close { slots, .. } if *slots == Live::EMPTY));
    if settings.optimization == OptimizationLevel::Readable {
      // Only reintroduce a lexical boundary when another binding really
      // needs the register. The earlier folds can remove all later uses.
      scope_closes(
        body,
        settings.cells | settings.parameters,
        ClosePosition::Function,
        settings,
      );
    }
  }
}
