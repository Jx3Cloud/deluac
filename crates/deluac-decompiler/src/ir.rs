//! Lift register instructions into expressions, statements and single-entry regions.
//! Registers remain explicit until the value/liveness pass can eliminate them.
mod assignments;
mod attempt;
mod branches;
pub(crate) mod compare;
mod condition;
mod constructors;
pub(crate) mod flow;
mod frames;
mod guards;
mod linear;
mod local_layout;
mod loops;
mod lowering;
mod method;
mod names;
mod nodes;
mod origins;
mod prototype;
pub(crate) mod results;
mod stack;
mod value_group;
mod values;
mod write;
pub(crate) use values::{logical_terms, shared_choice};
pub(crate) use write::{EvaluationLayout, LocalAttribute};

pub(crate) use crate::bytecode::Capture;
pub(crate) use assignments::{AssignmentWindowRecovery, UnchangedTarget};
pub(crate) use condition::{ChoiceFrame, Condition, ReferenceFrame};
use flow::{CaptureFlow, RegisterLiveness};
pub(crate) use guards::invert_guard;
use lowering::{LowerRegion, LoweringSchedule, RegionInput, RegionOutput, RetainDeadBlock};
use nodes::retained_repeat_test_base;
pub(super) use nodes::{bindings_reach_repeat_test, repeat_test_bindings};
pub(crate) use nodes::{
  CloseKind, ConditionalScope, Expr, IterationCaptures, JumpSite, LayoutRecovery, LocalScopeEnd,
  Node, ReturnSite, ScopeExit, Stmt, UnaryOp,
};
use prototype::entry_method_setup;
pub(crate) use prototype::{LiftAlternatives, LiftOptions};

use crate::bytecode::{
  fields, jump_target, Exit, InstructionGraph, NormalizedPrototype, Op, Operand, Store,
};
use crate::dialect::{CloseMode, RkPolicy};
use crate::func::Constant;
use crate::pass::Transform;
use crate::registers::Registers;
use crate::source::OptimizationLevel;
use crate::structure::{ControlFlowGraph, LoopRegion};
use attempt::LoweringAttempt;

pub(super) fn closed_slots(stmt: &Stmt) -> Registers {
  explicit_closes(stmt, false)
}

pub(super) fn explicit_closes(stmt: &Stmt, allow_loop_breaks: bool) -> Registers {
  let block = |b: &[Stmt], allow_loop_breaks| {
    b.iter().fold(Registers::EMPTY, |m, s| {
      m | explicit_closes(s, allow_loop_breaks)
    })
  };
  match stmt {
    Stmt::Close {
      slots,
      kind: CloseKind::Break(implicit),
      ..
    } if allow_loop_breaks => *slots & !*implicit,
    Stmt::Close {
      kind: CloseKind::ReturnJoin,
      ..
    } => Registers::EMPTY,
    Stmt::Close { slots, .. } => *slots,
    Stmt::Locals(slots, b, ..) => block(b, allow_loop_breaks) & !*slots,
    Stmt::If(_, a, b) => block(a, allow_loop_breaks) | block(b, allow_loop_breaks),
    Stmt::ElseIf(arms, tail) => arms
      .iter()
      .fold(block(tail, allow_loop_breaks), |m, (_, b)| {
        m | block(b, allow_loop_breaks)
      }),
    Stmt::While(a, _, b, ..) => block(a, false) | block(b, false),
    Stmt::For(_, _, b, _) | Stmt::Each(_, _, _, b, _) | Stmt::Repeat(b, _, ..) => block(b, false),
    _ => Registers::EMPTY,
  }
}

use Expr::{Reg, K};
fn rk(x: usize) -> Expr {
  match Operand::decode(x) {
    Operand::Register(r) => Reg(r),
    Operand::Constant(k) => K(k),
  }
}
fn retain_local_operand(operand: usize, dest: usize) -> Expr {
  if operand < dest {
    Expr::RetainedLocal(operand)
  } else {
    rk(operand)
  }
}
fn regs(start: usize, n: usize) -> Vec<Expr> {
  (start..start + n).map(Reg).collect()
}
pub(crate) fn binary(op: &'static str, a: Expr, b: Expr) -> Expr {
  Expr::Binary(op, Box::new(a), Box::new(b), None)
}
pub(crate) fn negate(e: Expr) -> Expr {
  match e {
    Expr::Unary(UnaryOp::Not, x) => *x,
    Expr::Binary("==", a, b, _) => Expr::Binary("~=", a, b, None),
    Expr::Binary("~=", a, b, _) => Expr::Binary("==", a, b, None),
    e => Expr::Unary(UnaryOp::Not, Box::new(e)),
  }
}
pub(super) fn boolean(e: Expr) -> Expr {
  if e.is_boolean() {
    e
  } else {
    Expr::Unary(
      UnaryOp::Not,
      Box::new(Expr::Unary(UnaryOp::Not, Box::new(e))),
    )
  }
}
// A backwards branch can wrap statements already lifted in the outer loop.
pub(super) fn has_free_break(body: &[Stmt]) -> bool {
  free_breaks(body) != 0
}

// Follow branches and local scopes. Stop at nested loops, which
// own all the breaks in their bodies.
pub(super) fn free_breaks(body: &[Stmt]) -> usize {
  body
    .iter()
    .map(|stmt| match stmt {
      Stmt::Break => 1,
      Stmt::If(_, yes, no) => free_breaks(yes) + free_breaks(no),
      Stmt::ElseIf(arms, tail) => {
        free_breaks(tail) + arms.iter().map(|(_, b)| free_breaks(b)).sum::<usize>()
      }
      Stmt::Locals(_, b, ..) => free_breaks(b),
      _ => 0,
    })
    .sum()
}

// A close at the end of a break arm can be implicit in the enclosing loop.
// Breaks in nested loops do not exit this iteration's scope.
fn loop_break_closes<'a>(
  body: &'a mut [Stmt],
  exits: &mut Vec<(usize, &'a mut Registers, &'a mut CloseKind)>,
  approaching: &impl Fn(usize) -> Registers,
) -> Registers {
  let mut body = body.iter_mut().peekable();
  let mut closed = Registers::EMPTY;
  while let Some(stmt) = body.next() {
    closed |= match stmt {
      // A break can precede more declarations in a labeled block.
      // Its physical close belongs to the exit edge. A close after
      // the break still delimits the lexical bindings of the block.
      Stmt::Close {
        slots, pc, kind, ..
      } => {
        if matches!(body.peek(), Some(Stmt::Break)) {
          exits.push((*pc, slots, kind));
          Registers::EMPTY
        } else {
          record_scope_close(slots, kind, approaching(*pc));
          *slots
        }
      }
      Stmt::Break => match body.next_if(|s| matches!(s, Stmt::Close { .. })) {
        Some(Stmt::Close { slots, kind, .. }) => {
          if let CloseKind::Scope(lexical) = kind {
            *lexical |= *slots;
          }
          *slots
        }
        _ => Registers::EMPTY,
      },
      Stmt::If(_, yes, no) => {
        loop_break_closes(yes, exits, approaching) | loop_break_closes(no, exits, approaching)
      }
      Stmt::ElseIf(arms, tail) => arms
        .iter_mut()
        .fold(loop_break_closes(tail, exits, approaching), |m, (_, b)| {
          m | loop_break_closes(b, exits, approaching)
        }),
      Stmt::Locals(_, body, LocalScopeEnd::Label(_)) => loop_break_closes(body, exits, approaching),
      _ => closed_slots(stmt),
    };
  }
  closed
}

fn record_scope_close(slots: &mut Registers, kind: &mut CloseKind, open: Registers) {
  let physical = *slots & open;
  if physical == Registers::EMPTY {
    // An unreachable close can already carry the lexical bindings of
    // a preceding goto. Recomputing VM reachability must preserve them.
    match kind {
      CloseKind::Scope(lexical) => *lexical |= *slots,
      CloseKind::Break(_) => *kind = CloseKind::Scope(*slots),
      CloseKind::ReturnJoin => {}
    }
  }
  *slots = physical;
}

fn loop_close_base(body: &[Stmt]) -> Option<usize> {
  body
    .iter()
    .filter_map(|stmt| match stmt {
      Stmt::Close {
        kind: CloseKind::ReturnJoin,
        ..
      } => None,
      Stmt::Close { base, .. } => Some(*base),
      Stmt::If(_, yes, no) => loop_close_base(yes)
        .into_iter()
        .chain(loop_close_base(no))
        .min(),
      Stmt::ElseIf(arms, tail) => arms
        .iter()
        .filter_map(|(_, arm)| loop_close_base(arm))
        .chain(loop_close_base(tail))
        .min(),
      Stmt::Locals(_, body, ..) => loop_close_base(body),
      _ => None,
    })
    .min()
}

struct FirstReferences {
  constants: Vec<usize>,
  // The first use proving all 256 RK indices have been allocated.
  rk_full: usize,
  // Nil and boolean constants outside the encodable operand range.
  overflow_nil: bool,
  overflow_booleans: [bool; 2],
  upvalues: Vec<usize>,
}

#[derive(Clone, Copy)]
struct IterationLabel {
  target: usize,
  live: Registers,
  // An earlier unconditional edge can be threaded through the latch.
  // A later conditional goto to the same label establishes its identity.
  last_guarded_jump: Option<usize>,
  // The jump over an else arm identifies the continuation shared by
  // its siblings. Only jumps before this join can belong to that chain.
  arm_join: Option<usize>,
}

impl IterationLabel {
  fn new(target: usize, live: Registers) -> Self {
    Self {
      target,
      live,
      last_guarded_jump: None,
      arm_join: None,
    }
  }

  fn transfer(self, site: JumpSite) -> Stmt {
    Stmt::Goto {
      label: self.target,
      live: self.live,
      site,
    }
  }
}

struct Lift<'a> {
  f: &'a NormalizedPrototype<'a>,
  graph: InstructionGraph<'a>,
  blocks: Option<ControlFlowGraph>,
  optimization: OptimizationLevel,
  options: LiftOptions,
  // Only readable output needs observations of discarded tests.
  retained_tests: Option<condition::TestObservations>,
  attempt: LoweringAttempt,
  all_captures: Registers,
  captures: std::cell::OnceCell<CaptureFlow>,
  loop_headers: std::cell::OnceCell<std::collections::BTreeMap<usize, usize>>,
  loop_regions: std::collections::BTreeMap<usize, Vec<LoopRegion>>,
  next_control: std::cell::OnceCell<Vec<usize>>,
  store_runs: std::cell::OnceCell<frames::StoreRuns>,
  register_liveness: std::cell::OnceCell<RegisterLiveness>,
  first_references: std::cell::OnceCell<FirstReferences>,
  lowering: std::cell::OnceCell<std::rc::Rc<LoweringSchedule<'a>>>,
}
impl<'a> Lift<'a> {
  #[cfg(all(test, feature = "lua51"))]
  fn new(f: &'a NormalizedPrototype<'a>, optimization: OptimizationLevel) -> Self {
    Self::with_options(f, optimization, LiftOptions::default())
  }

  fn with_options(
    f: &'a NormalizedPrototype<'a>,
    optimization: OptimizationLevel,
    options: LiftOptions,
  ) -> Self {
    Self::with_graph(
      f,
      optimization,
      options,
      InstructionGraph::for_code(&f.code),
    )
  }

  fn with_graph(
    f: &'a NormalizedPrototype<'a>,
    optimization: OptimizationLevel,
    options: LiftOptions,
    graph: InstructionGraph<'a>,
  ) -> Self {
    Self {
      f,
      attempt: LoweringAttempt::new(f),
      all_captures: graph.captures_in(0..f.code.len()),
      graph,
      blocks: None,
      retained_tests: None,
      optimization,
      options,
      captures: std::cell::OnceCell::new(),
      loop_headers: std::cell::OnceCell::new(),
      loop_regions: std::collections::BTreeMap::new(),
      next_control: std::cell::OnceCell::new(),
      store_runs: std::cell::OnceCell::new(),
      register_liveness: std::cell::OnceCell::new(),
      first_references: std::cell::OnceCell::new(),
      lowering: std::cell::OnceCell::new(),
    }
  }
  fn ins(&self, pc: usize) -> Option<crate::bytecode::Fields> {
    Some(fields(*self.f.code.get(pc)?))
  }
  // A bare return on 5.4+ records the first free register even on an
  // early exit. The implicit function return only describes the outer scope.
  fn bare_return_base(&self, pc: usize) -> Option<usize> {
    match self.ins(pc)? {
      (Op::Return, base, 1, ..) if self.f.compiler.final_local_count => Some(base),
      _ => None,
    }
  }
  fn tracks_assignment_operands(&self) -> bool {
    self.optimization == OptimizationLevel::Roundtrip
      || self.options.assignment_windows != AssignmentWindowRecovery::Disabled
  }
  // Lua 5.3.3 through 5.3.6 intern nil and boolean RK operands even after
  // the first 256 constants. A direct store would then use LOADK.
  // A staged LOADBOOL/LOADNIL spelling also works on earlier 5.3
  // releases, where a full constant window can force the same load.
  // A missing boolean represents a nil store.
  fn prefers_staged_literal(&self, end: usize, boolean: Option<bool>) -> bool {
    match self.f.compiler.rk {
      RkPolicy::InternLiterals => true,
      // Lua 5.4+ keeps a LOADTRUE, LOADFALSE or LOADNIL when a direct
      // store interns a literal beyond the operand window. In that case
      // the pool itself is the only evidence of the attempted store.
      RkPolicy::KeepLiteralLoads => {
        let refs = self.first_references();
        !boolean.map_or(refs.overflow_nil, |b| refs.overflow_booleans[b as usize])
      }
      _ => self.first_references().rk_full >= end,
    }
  }

  fn first_constant_references(&self) -> &[usize] {
    &self.first_references().constants
  }
  fn first_references(&self) -> &FirstReferences {
    self.first_references.get_or_init(|| {
      let mut constants = vec![usize::MAX; self.f.constant_pool().len()];
      let mut upvalues = vec![usize::MAX; usize::from(self.f.signature.upvalues)];
      for (pc, arg) in self.f.code.arguments() {
        use crate::bytecode::Argument;
        let entry = match arg {
          Argument::Constant(index) => constants.get_mut(index),
          Argument::Upvalue(index) => upvalues.get_mut(index),
          _ => None,
        };
        if let Some(first) = entry {
          *first = (*first).min(pc);
        }
      }
      // Normalizing an access through _ENV to GETGLOBAL or SETGLOBAL
      // hides its upvalue operand, but it still fixes capture order.
      if let Some(first) = self.f.environment.and_then(|index| upvalues.get_mut(index)) {
        let earlier = (*first).min(self.f.code.len());
        if let Some(pc) = self.f.code[..earlier]
          .iter()
          .position(|word| matches!(word.op, Op::GetGlobal | Op::SetGlobal))
        {
          *first = pc;
        }
      }
      let overflow = self
        .f
        .constant_pool()
        .get(Operand::RK_LIMIT..)
        .unwrap_or_default();
      FirstReferences {
        overflow_nil: overflow.contains(&Constant::Nil),
        overflow_booleans: [false, true].map(|value| overflow.contains(&Constant::Bool(value))),
        rk_full: constants
          .iter()
          .skip(Operand::RK_LIMIT - 1)
          .copied()
          .min()
          .unwrap_or(usize::MAX),
        constants,
        upvalues,
      }
    })
  }
  fn assigned_call_result_before_store(&self, pc: usize, store: Store) -> Option<usize> {
    // The call fills a temporary, then a MOVE updates the binding that
    // supplies an operand to the store.
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    let copied_result = |copy: usize| {
      let (Op::Call, base, _, 2, _) = self.ins(copy.checked_sub(1)?)? else {
        return None;
      };
      let (Op::Move, dst, src, ..) = self.ins(copy)? else {
        return None;
      };
      (base == src && dst < src).then_some((dst, base))
    };
    let previous = pc.checked_sub(1)?;
    if let Some((dst, _)) = copied_result(previous) {
      return Some(dst);
    }
    let Store::Field {
      table,
      key: Operand::Register(key),
      value: Operand::Register(source),
    } = store
    else {
      return None;
    };
    let call = pc.checked_sub(3)?;
    let (dst, base) = copied_result(call + 1)?;
    // A computed key can reuse the result's temporary after its value
    // has moved into the local used by the store.
    (dst == source
      && base == key
      && table < key
      && self.graph.value_destination(previous) == Some(key)
      && self.graph.lift(previous).ok()?.exit == Exit::Next
      && self.graph.at(previous)?.flow.reads & !Registers::below(key) == Registers::EMPTY
      && !self.has_external_entry(call, pc + 1))
    .then_some(source)
  }
  fn retains_assigned_field_receiver(&self, pc: usize, table: usize, result: usize) -> bool {
    // The first call assigns its result to an existing local. The next
    // call reuses the temporary for the field value.
    table < result
      && result < 256
      && pc >= 4
      && matches!(self.ins(pc - 4), Some((Op::Call, slot, _, 2, _)) if slot == result)
      && matches!(self.ins(pc - 3), Some((Op::Move, dst, src, ..)) if dst == table && src == result)
      && matches!(self.ins(pc - 2), Some((Op::GetUpval | Op::GetGlobal, slot, ..)) if slot == result)
      && matches!(self.ins(pc - 1), Some((Op::Call, slot, 1, 2, _)) if slot == result)
  }

  fn retain_field_read_before_next_store(&self, pc: usize, table: usize, result: usize) -> bool {
    if self.optimization != OptimizationLevel::Roundtrip || !(table < result && result < 255) {
      return false;
    }
    // The next field read allocates above this store's value. Inlining the
    // first read would free its slot and shift the second read down.
    pc.checked_sub(1).is_some_and(|read| {
      matches!(self.ins(read), Some((Op::GetTable, dst, receiver, key, _))
        if dst == result && receiver < result && key >= 256)
    }) && matches!(self.ins(pc + 1), Some((Op::GetTable, dst, receiver, key, _))
      if dst == result + 1 && receiver < result && key >= 256)
      && matches!(self.ins(pc + 2), Some((Op::SetTable, dst, key, value, _))
        if dst < result && key >= 256 && value == result + 1)
  }

  fn retains_key_before_next_store(
    &self,
    pc: usize,
    table: usize,
    key: usize,
    value: usize,
  ) -> bool {
    // The second store still uses the slot above the first key after the
    // first assignment has completed. Keep that key's slot reserved.
    if self.optimization != OptimizationLevel::Roundtrip
      || key >= 256
      || key <= table
      || value != key + 1
      || pc < 2
      || !matches!(self.ins(pc - 2), Some((Op::Call, a, _, 2, _)) if a == key)
      || !matches!(self.ins(pc - 1), Some((Op::GetTable, a, _, _, _)) if a == value)
      || !matches!(self.ins(pc + 1), Some((Op::GetGlobal, a, _, _, _)) if a == value)
      || !matches!(self.ins(pc + 2), Some((Op::GetTable, a, b, _, _)) if a == value && b == value)
    {
      return false;
    }
    if matches!(self.ins(pc + 3), Some((Op::SetTable, a, b, _, _)) if a == table && b == value) {
      return true;
    }

    // A short-circuit value can keep the computed key live until either
    // operand has supplied the value for the second store.
    let result = value + 1;
    let supplies_result = |at| self.graph.value_destination(at) == Some(result);
    supplies_result(pc + 3)
      && matches!(self.ins(pc + 4), Some((Op::Test, tested, _, _, _)) if tested == result)
      && matches!(self.ins(pc + 5), Some((Op::Jmp, ..)))
      && self.target(pc + 5) == Some(pc + 7)
      && supplies_result(pc + 6)
      && matches!(self.ins(pc + 7), Some((Op::SetTable, a, b, c, _)) if a == table && b == value && c == result)
  }
  fn target(&self, pc: usize) -> Option<usize> {
    jump_target(&self.f.code, pc)
  }
  fn active_iteration_label(&self, target: usize) -> Option<IterationLabel> {
    self
      .attempt
      .iteration_labels
      .iter()
      .rev()
      .find(|label| label.target == target)
      .copied()
  }
  fn has_label(&self, pc: usize) -> bool {
    self
      .attempt
      .labels
      .as_ref()
      .is_some_and(|plan| plan.targets.contains(&pc))
  }
  fn explicit_transfers(&self) -> Option<&std::collections::BTreeMap<usize, usize>> {
    self.attempt.labels.as_ref()?.transfers.as_ref()
  }
  fn plain_jump_target(&self, pc: usize) -> Option<usize> {
    let instruction = self.graph.lift(pc).ok()?;
    instruction.has_zero_jump_operand().then_some(())?;
    instruction.exit.jump()
  }
  fn push_statement(&self, body: &mut Vec<Stmt>, mut statement: Stmt, next: usize, end: usize) {
    // A physical CLOSE emitted for a goto belongs to the jump, not to a
    // second lexical block ending before it. Keep the fallthrough CLOSE.
    if body
      .last()
      .is_some_and(|prev| self.goto_owns_close(prev, &statement))
    {
      body.pop();
    }
    if self.optimization == OptimizationLevel::Roundtrip {
      guards::bindings::RetainGuardBindings {
        lift: self,
        next,
        end,
      }
      .apply((body.as_mut_slice(), &mut statement));
    }
    body.push(statement);
  }
  fn conditional_scope(
    &self,
    body: &mut Vec<Stmt>,
    start: usize,
    latch: usize,
    exit: usize,
  ) -> Option<ConditionalScope> {
    if self.all_captures == Registers::EMPTY {
      return None;
    }
    let base = loop_close_base(body)?;
    let captures = self.iteration_captures(body, start..latch, exit, base, Registers::EMPTY);
    Some(ConditionalScope {
      first_local: base,
      captures,
      closes_after_test: self.closes_after_loop_test(latch, exit),
    })
  }
  fn closes_after_loop_test(&self, latch: usize, exit: usize) -> bool {
    // Normalizing a closing break can produce the same pair of CLOSEs
    // as a repeat test. Only the original backward test restarts a repeat.
    if self.f.compiler.normalized_repeat_close {
      return self
        .f
        .code
        .get(latch)
        .is_some_and(|word| word.origin == crate::bytecode::WordOrigin::RepeatRestart);
    }
    let Some(test) = latch.checked_sub(5) else {
      return false;
    };
    // Lua emits one close for a true until test and another for a false
    // test. The false edge lands on its CLOSE before going around again.
    matches!(
      (self.ins(test), self.ins(latch - 3), self.ins(latch - 1)),
      (Some((Op::Eq | Op::Lt | Op::Le | Op::Test, ..)), Some((Op::Close, exit_base, ..)), Some((Op::Close, repeat_base, ..)))
        if exit_base == repeat_base
    ) && self.target(test + 1) == Some(latch - 1)
      && self.ins(test + 1).is_some_and(|ins| ins.0 == Op::Jmp)
      && self.ins(latch - 2).is_some_and(|ins| ins.0 == Op::Jmp)
      && self.target(latch - 2) == Some(exit)
  }
  fn iteration_captures(
    &self,
    body: &mut Vec<Stmt>,
    region: std::ops::Range<usize>,
    exit: usize,
    base: usize,
    bindings: Registers,
  ) -> Box<IterationCaptures> {
    let (start, latch) = (region.start, region.end);
    let mut captures = Box::new(IterationCaptures {
      body_start: start,
      base,
      label: None,
      shared_close: crate::registers::Registers::EMPTY,
      lexical: Registers::EMPTY,
      carried: self.captured_at(start),
      reusable: Registers::EMPTY,
      live_at_exit: Registers::ALL,
    });
    if self.all_captures == Registers::EMPTY {
      return captures;
    }
    // A shared CLOSE can come from a closing jump or from an explicit
    // close after the loop. It ends the lifetime of the incoming values.
    let shared_exit =
      self.f.language.closing_variables || self.f.compiler.closes == CloseMode::Jump;
    captures.live_at_exit =
      if let Some((Op::Close, first, ..)) = self.ins(exit).filter(|_| shared_exit) {
        captures.shared_close = !Registers::below(first);
        self.live_after_close(exit, exit + 1, first)
      } else {
        self.live_at(exit)
      };
    let targets = if self.attempt.graph_budget.is_some() {
      self.exit_targets(exit)
    } else {
      vec![exit]
    };
    if targets.iter().any(|&target| target >= self.f.code.len()) {
      return captures;
    }
    let open = targets.iter().fold(
      captures.carried | self.captured_at(latch),
      |open, &target| {
        let mut incoming = self.captured_at(target);
        if shared_exit {
          if let Some((Op::Close, first, ..)) = self.ins(target) {
            incoming &= Registers::below(first);
          }
        }
        open | incoming
      },
    );
    let private = self.all_captures & !(open | captures.live_at_exit);
    // A close at the latch may end the visible iterator bindings. Other
    // close instructions can end a body-local scope anywhere in the loop.
    let at_latch = matches!(body.last(), Some(Stmt::Close { pc, .. }) if *pc + 1 == latch);
    let split = body.len() - usize::from(at_latch);
    let (statements, tail) = body.split_at_mut(split);
    let approaching = |pc| self.captured_at(pc);
    let mut native = match tail {
      [Stmt::Close { slots, .. }] => *slots & bindings & private,
      _ => Registers::EMPTY,
    };
    // Lua 5.1 closes the hidden controls too. Lua 5.2 and 5.3 start at
    // the visible iterator bindings or just above them when only
    // body locals need closing.
    let exits_loop = |pc| {
      let Some((Op::Close, first, ..)) = self.ins(pc) else {
        return false;
      };
      let iterator_close = self.f.compiler.closes == CloseMode::Jump
        && bindings != Registers::EMPTY
        && (first == base + 3 || first == base + 3 + bindings.count());
      // A nested break can close just the arm's locals on its way out.
      // The unreachable scope close identifies their original base.
      let local_exit = self.f.compiler.closes == CloseMode::Jump
        && first >= base
        && matches!(self.ins(pc+2), Some((Op::Close, local, ..)) if local==first);
      let closing_jump = self.f.code.get(pc + 1).is_some_and(|word| {
        word.origin == crate::bytecode::WordOrigin::ClosingJump { shared: false }
      });
      let Some(target) = self.plain_jump_target(pc + 1) else {
        return false;
      };
      // A jump to the next outer iteration also ends the inner
      // iterator bindings. The close cannot affect a later use of
      // those bindings in the current iteration.
      if (target >= exit || target < start)
        && self
          .scope_exit(pc + 1)
          .is_some_and(|scope| scope.physical_pc == pc)
      {
        return true;
      }
      (first == base
        || iterator_close
        || local_exit
        || closing_jump
        || self.terminal_goto(pc + 1).is_some())
        && targets.contains(&target)
    };
    for (pc, word) in self.f.code.iter().enumerate().take(latch - 1).skip(start) {
      let (op, a, _, _, _) = fields(*word);
      if op == Op::Close && !exits_loop(pc) {
        native &= !(self.captured_at(pc) & !Registers::below(a));
      }
    }
    let mut break_closes = Vec::new();
    native &= !loop_break_closes(statements, &mut break_closes, &approaching);
    for (pc, slots, kind) in break_closes {
      if exits_loop(pc) {
        // An earlier arm can make the compiler emit CLOSE even when the
        // captured slot is never open along this particular break path.
        *kind = CloseKind::Break(*slots & private & !bindings);
        *slots &= self.captured_at(pc) & !native;
        // A terminal jump represented as break is followed only
        // by the implicit return. It closes the outer bindings too.
        if self.terminal_goto(pc + 1).is_some() {
          *slots &= !captures.carried;
        }
      } else {
        record_scope_close(slots, kind, approaching(pc));
      }
    }
    // The shared exit reads the same slots on the break path. That
    // use cannot keep bindings alive across the normal latch, even
    // when body locals and the iterator have separate close levels.
    for stmt in statements.iter_mut().rev() {
      let Stmt::Close { live_after, .. } = stmt else {
        break;
      };
      if !at_latch {
        break;
      }
      *live_after &= !captures.shared_close | captures.live_at_exit | captures.carried;
    }
    if let [stmt @ Stmt::Close { .. }] = tail {
      let Stmt::Close {
        slots,
        kind,
        live_after,
        ..
      } = stmt
      else {
        unreachable!();
      };
      *live_after &= !captures.shared_close | captures.live_at_exit | captures.carried;
      *slots &= !native;
      record_scope_close(slots, kind, approaching(latch - 1));
      if stmt.empty_close() {
        body.pop();
      }
    }
    captures.lexical = native;
    captures
  }
  fn else_arms(
    &mut self,
    fallthrough: usize,
    otherwise: usize,
    join: usize,
    depth: usize,
    loop_exit: Option<usize>,
  ) -> Option<(Vec<Stmt>, Vec<Stmt>)> {
    let yes = self.region(fallthrough, otherwise - 1, depth, loop_exit)?;
    let no = if otherwise == join {
      vec![Stmt::Empty]
    } else {
      self.else_region(otherwise, join, depth, loop_exit)?
    };
    Some((yes, no))
  }
  fn skipped_arm_end(
    &self,
    jump: usize,
    end: usize,
    local_target: impl FnOnce(usize) -> usize,
  ) -> Option<usize> {
    let (Op::Jmp, ..) = self.ins(jump)? else {
      return None;
    };
    let target = local_target(self.target(jump)?);
    (jump + 1 < target && target <= end && !self.has_external_entry(jump, target)).then_some(target)
  }

  fn threaded_arm_join(&self, end: usize, loop_exit: Option<usize>) -> Option<usize> {
    let (Op::Jmp, ..) = self.ins(end)? else {
      return None;
    };
    let target = self.target(end)?;
    (target > end
      || loop_exit == Some(end + 1) && self.unconditional_back_edge(end) == Some(target))
    .then_some(target)
  }

  // Lua interns truthy string tests even when the condition emits no code.
  fn folded_string_condition(&self, arm: std::ops::Range<usize>) -> Option<Expr> {
    let references = self.first_constant_references();
    let first = references
      .iter()
      .position(|pc| arm.contains(pc))
      .or_else(|| (arm.end == self.f.code.len()).then_some(references.len()))?;
    let count = (0..first)
      .rev()
      .take_while(|&index| {
        references[index] == usize::MAX && self.f.constants[index].as_string().is_some()
      })
      .count();
    (first - count..first)
      .map(Expr::K)
      .reduce(|a, b| binary("and", a, b))
  }

  fn folded_string_anchor(&self, arm: std::ops::Range<usize>) -> Option<usize> {
    self
      .first_constant_references()
      .windows(2)
      .zip(self.f.constants.iter())
      .filter_map(|(pcs, constant)| {
        (pcs[0] == usize::MAX && constant.as_string().is_some() && arm.contains(&pcs[1]))
          .then_some(pcs[1])
      })
      .max()
  }

  fn else_region(
    &mut self,
    start: usize,
    join: usize,
    depth: usize,
    loop_exit: Option<usize>,
  ) -> Option<Vec<Stmt>> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return self.region(start, join, depth, loop_exit);
    }
    let RegionOutput {
      statements: mut body,
      continuation: next,
    } = LowerRegion.apply(RegionInput {
      lift: self,
      start,
      end: join,
      depth,
      loop_exit,
    })?;
    // Lua can omit the test of an always-true elseif. A jump to the
    // very next instruction is the only trace of its empty else.
    let empty_else = next + 1 == join && self.plain_jump_target(next) == Some(join);
    let skips_suffix =
      empty_else || self.skipped_arm_end(next, join, |target| target) == Some(join);
    if !skips_suffix && next < join {
      // A returning else arm can still have a lexical CLOSE or
      // retained statements before the enclosing branch joins.
      RetainDeadBlock {
        next,
        end: join,
        depth,
        loop_exit,
      }
      .apply((self, &mut body));
      return Some(body);
    }
    let literal = self.folded_string_condition(start..next);
    if skips_suffix {
      // An elseif with an always-true condition still ends with a jump
      // over the subsequent arms, which Lua keeps in the prototype.
      let saved = self.attempt.checkpoint();
      let tail = if empty_else {
        Some(vec![Stmt::Empty])
      } else {
        self.else_region(next + 1, join, depth + 1, loop_exit)
      };
      if let Some(tail) = tail {
        return Some(vec![Stmt::If(
          Condition::synthetic(literal.unwrap_or(Expr::Bool(true))),
          body,
          tail,
        )]);
      }
      self.attempt.restore(saved);
    } else if let Some(literal) = literal {
      return Some(vec![Stmt::If(
        Condition::synthetic(literal),
        body,
        Vec::new(),
      )]);
    }
    Some(body)
  }
  fn region(
    &mut self,
    start: usize,
    end: usize,
    depth: usize,
    loop_exit: Option<usize>,
  ) -> Option<Vec<Stmt>> {
    let RegionOutput {
      statements: mut body,
      continuation: next,
    } = LowerRegion.apply(RegionInput {
      lift: self,
      start,
      end,
      depth,
      loop_exit,
    })?;
    RetainDeadBlock {
      next,
      end,
      depth,
      loop_exit,
    }
    .apply((self, &mut body));
    Some(body)
  }
}

pub(crate) fn global_name<'a>(f: &'a NormalizedPrototype<'_>, k: usize) -> Option<&'a str> {
  let s = f.constants.get(k)?.as_string()?;
  f.language.global_identifier(s)
}
