//! Structured expressions, statements, and function prototypes.

use super::write::AssignmentTargets;
use super::Condition;
use crate::bytecode::{Capture, NormalizedPrototype, Operand, Word};
use crate::registers::{range, slot, Registers};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnaryOp {
  Minus,
  BitNot,
  Not,
  Length,
  // A NOT instruction negates a value. Its result can feed a separate test.
  MaterializedNot,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Expr {
  Reg(usize),
  // This operand requires an existing local binding.
  RetainedLocal(usize),
  Up(usize),
  // GETTABUP / SETTABUP read this table after evaluating the key and
  // stored value. An ordinary Up operand came from an earlier GETUPVAL.
  TableUpvalue(usize),
  Global(usize),
  K(usize),
  Bool(bool),
  Nil,
  // An assignment evaluates nil in a temporary and pads its remaining values.
  PaddedNil,
  // Preserve a literal write that anchors a local or a branch assignment.
  RetainedInitializer(Box<Expr>),
  Field(Box<Expr>, Box<Expr>),
  Unary(UnaryOp, Box<Expr>),
  // Keep the allocation slot for field updates, copied results and concatenations.
  Binary(&'static str, Box<Expr>, Box<Expr>, Option<usize>),
  // The original call base remains available after folding its operands.
  Call(Box<Expr>, Vec<Expr>, usize),
  Method(Box<Expr>, String, Vec<Expr>, usize),
  Varargs,
  LegacyArgs,
  Spread(Box<Expr>),
  // Parentheses restrict a call or vararg expression to one result.
  SingleResult(Box<Expr>),
  Table {
    base: usize,
    fields: Vec<(Option<Expr>, Expr)>,
    remaining_records: u64,
    batch_size: usize,
    // A MOVE at the end of a branch copied the constructed table.
    copied_to: Option<usize>,
  },
  Closure {
    // Retain the allocation slot when a store consumes this closure.
    base: usize,
    prototype: usize,
    captures: Vec<Capture>,
    recursive_declaration: bool,
    tested: bool,
  },
}

#[derive(Debug)]
pub(crate) struct IterationCaptures {
  // Entry of the user-written body, after the loop binds its variables.
  pub body_start: usize,
  // Original frame base. In a for loop the compiler may reuse a
  // control slot for the first variable visible inside the body.
  pub base: usize,
  // The terminal label belongs to the loop, outside all scopes
  // recovered from declarations in its body.
  pub label: Option<usize>,
  pub shared_close: Registers,
  pub lexical: Registers,
  pub carried: Registers,
  // Slots captured elsewhere can hold private locals in this iterator.
  pub reusable: Registers,
  pub live_at_exit: Registers,
}

// As with assignment origins, the location identifies debug names but
// does not change the effect of the loop.
impl PartialEq for IterationCaptures {
  fn eq(&self, other: &Self) -> bool {
    self.base == other.base
      && self.label == other.label
      && self.shared_close == other.shared_close
      && self.lexical == other.lexical
      && self.carried == other.carried
      && self.reusable == other.reusable
      && self.live_at_exit == other.live_at_exit
  }
}

#[derive(Debug, PartialEq)]
pub(crate) struct ConditionalScope {
  pub first_local: usize,
  pub captures: Box<IterationCaptures>,
  pub closes_after_test: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LocalScopeEnd {
  // This boundary must survive even at the end of a conditional arm.
  Explicit,
  Inferred,
  Shared,
  BeforeReuse,
  // A goto can cross declarations only if the label ends this block.
  Label(usize),
}

#[derive(Debug, PartialEq)]
pub(crate) enum CloseKind {
  // A scope can require CLOSE even when every path to it has no open upvalue.
  Scope(Registers),
  Break(Registers),
  // The next instruction also closes every upvalue by returning. Use this
  // boundary to recover its lexical declarations when their layout is known.
  ReturnJoin,
}

// The block's lexical CLOSE can be skipped. A jump can close the
// bindings itself, land on a shared CLOSE, or keep some of them open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScopeExit {
  pub lexical_pc: usize,
  pub physical_pc: usize,
  pub base: usize,
  pub closed: Registers,
  pub escaped: Registers,
}

impl ScopeExit {
  pub fn bindings(self) -> Registers {
    self.closed | self.escaped
  }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct JumpSite {
  pub pc: usize,
  pub scope: Option<ScopeExit>,
}

// As for return sites, the instruction offsets are local to one lift.
impl PartialEq for JumpSite {
  fn eq(&self, other: &Self) -> bool {
    let effect = |site: &Self| site.scope.map(|s| (s.base, s.closed, s.escaped));
    effect(self) == effect(other)
  }
}

// A return or tail call owns the last instruction in this range.
// Expand it only over producers absorbed by this particular exit.
#[derive(Debug)]
pub(crate) struct ReturnSite {
  pub base: usize,
  pub(super) instructions: std::ops::Range<usize>,
  /// A zero-result return can still identify the first free register.
  pub reserved: Registers,
}

impl ReturnSite {
  // A nested call, constructor or vararg can reserve slots before
  // RETURN. Consult the frame at the end of the complete expression.
  pub(crate) fn after_observer(&self, frames: &[super::ReferenceFrame]) -> bool {
    frames
      .get(self.instructions.end.saturating_sub(1))
      .is_some_and(|frame| frame.observed)
  }

  pub(super) fn at(base: usize, pc: usize) -> Self {
    Self {
      base,
      instructions: pc..pc + 1,
      reserved: Registers::EMPTY,
    }
  }

  pub fn range(&self) -> std::ops::Range<usize> {
    self.instructions.clone()
  }

  pub fn instructions<'a>(&self, code: &'a [Word]) -> Option<&'a [Word]> {
    code.get(self.instructions.clone())
  }

  pub fn through<'a>(&self, code: &'a [Word]) -> Option<&'a [Word]> {
    code.get(..self.instructions.end)
  }
}

// Identical exits in separate arms can still share one continuation.
impl PartialEq for ReturnSite {
  fn eq(&self, other: &Self) -> bool {
    self.base == other.base
  }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Stmt {
  Set(AssignmentTargets, Vec<Expr>),
  // Operand folding can erase the register that held the original callable.
  Call {
    base: usize,
    expression: Expr,
  },
  // Synthesized returns have no original instruction or base.
  Return {
    site: Option<ReturnSite>,
    values: Vec<Expr>,
  },
  Break,
  Label(usize),
  // A jump to the terminal label of an enclosing iteration. Carry the
  // successor's live registers across the statements skipped by the jump.
  Goto {
    label: usize,
    live: Registers,
    site: JumpSite,
  },
  // Retains a branch that contains no executable statements.
  Empty,
  Close {
    slots: Registers,
    pc: usize,
    base: usize,
    live_after: Registers,
    kind: CloseKind,
  },
  Locals(Registers, Vec<Stmt>, LocalScopeEnd),
  List(usize, usize, Vec<Expr>),
  If(Condition, Vec<Stmt>, Vec<Stmt>),
  ElseIf(Vec<(Condition, Vec<Stmt>)>, Vec<Stmt>),
  // Only loops need the capture sets. Keep them outside the space
  // reserved for every statement, including simple register writes.
  For(usize, Vec<Expr>, Vec<Stmt>, Box<IterationCaptures>),
  Each(usize, usize, Vec<Expr>, Vec<Stmt>, Box<IterationCaptures>),
  While(Vec<Stmt>, Condition, Vec<Stmt>, Option<ConditionalScope>),
  // The test's first temporary distinguishes locals still in scope at until.
  Repeat(
    Vec<Stmt>,
    Condition,
    Option<ConditionalScope>,
    Option<usize>,
  ),
}

impl Stmt {
  pub(crate) fn closes_before_label(&self, target: usize) -> bool {
    let Self::Locals(slots, inner, _) = self else {
      return false;
    };
    Self::any_in(inner, |stmt| {
      // When the label is the lexical close, the binding must reach
      // the label itself. A do block would move that close earlier.
      matches!(stmt, Self::Goto {label, site, ..}
      if *label == target && site.scope.is_some_and(|s| {
        s.lexical_pc != target && s.bindings() & *slots != Registers::EMPTY
      }))
    })
  }

  pub(crate) fn any_in(body: &[Stmt], mut test: impl FnMut(&Stmt) -> bool) -> bool {
    fn walk(body: &[Stmt], test: &mut impl FnMut(&Stmt) -> bool) -> bool {
      body.iter().any(|stmt| {
        test(stmt)
          || match stmt {
            Stmt::Locals(_, b, _)
            | Stmt::For(_, _, b, _)
            | Stmt::Each(_, _, _, b, _)
            | Stmt::Repeat(b, ..) => walk(b, test),
            Stmt::If(_, a, b) | Stmt::While(a, _, b, _) => walk(a, test) || walk(b, test),
            Stmt::ElseIf(arms, tail) => arms.iter().any(|(_, b)| walk(b, test)) || walk(tail, test),
            _ => false,
          }
      })
    }
    walk(body, &mut test)
  }

  pub(crate) fn visit(body: &[Stmt], mut visit: impl FnMut(&Stmt)) {
    Self::any_in(body, |statement| {
      visit(statement);
      false
    });
  }

  // Synthetic consumers participate in substitution without borrowing
  // allocation evidence from any of the original exits.
  pub(crate) fn synthetic_return(values: Vec<Expr>) -> Self {
    Self::Return { site: None, values }
  }

  pub(crate) fn locals(slots: Registers, body: Vec<Stmt>) -> Self {
    Self::Locals(slots, body, LocalScopeEnd::Inferred)
  }

  pub(crate) fn empty_close(&self) -> bool {
    match self {
      Self::Close { slots, kind, .. } => match kind {
        CloseKind::Scope(lexical) | CloseKind::Break(lexical) => {
          (*slots | *lexical) == Registers::EMPTY
        }
        CloseKind::ReturnJoin => *slots == Registers::EMPTY,
      },
      _ => false,
    }
  }

  pub fn local_initializer(&self) -> Option<Registers> {
    let Self::Set(targets, values) = self else {
      return None;
    };
    let slots = targets.iter().try_fold(Registers::EMPTY, |slots, target| {
      let Expr::Reg(slot) = target else {
        return None;
      };
      Some(slots | crate::registers::slot(*slot))
    })?;
    (slots != Registers::EMPTY
      && slots.count() == targets.len()
      && (values.iter().all(|v| v.reads() & slots == Registers::EMPTY)
        || matches!((targets.as_slice(), values.as_slice()),
          ([Expr::Reg(dst)], [Expr::Closure { base, recursive_declaration: true, .. }]) if dst == base)))
    .then_some(slots)
  }

  // A call fills a contiguous run starting at its callee. A copy to
  // another destination updates an existing binding instead.
  pub(crate) fn call_initializer(&self) -> Option<Registers> {
    let Self::Set(targets, values) = self else {
      return None;
    };
    let [Expr::Call(.., base) | Expr::Method(.., base)] = values.as_slice() else {
      return None;
    };
    if !targets
      .iter()
      .zip(*base..)
      .all(|(target, r)| *target == Expr::Reg(r))
    {
      return None;
    }
    self.local_initializer()
  }

  pub(crate) fn literal_initializer(&self) -> Option<usize> {
    let Self::Set(targets, values) = self else {
      return None;
    };
    match (targets.as_slice(), values.as_slice()) {
      ([Expr::Reg(slot)], [Expr::K(_) | Expr::Bool(_) | Expr::Nil]) => Some(*slot),
      _ => None,
    }
  }

  pub(crate) fn closure_initializer(&self) -> Option<usize> {
    let Self::Set(to, from) = self else {
      return None;
    };
    match (to.as_slice(), from.as_slice()) {
      ([Expr::Reg(dst)], [Expr::Closure { base, .. }]) if dst == base => Some(*dst),
      _ => None,
    }
  }

  pub(crate) fn table_destination(&self) -> Option<usize> {
    let Self::Set(to, from) = self else {
      return None;
    };
    match (to.as_slice(), from.as_slice()) {
      ([Expr::Reg(dst)], [Expr::Table { .. }]) => Some(*dst),
      _ => None,
    }
  }

  pub fn free_registers(&self) -> Registers {
    let all = |v: &[Expr]| v.iter().fold(Registers::EMPTY, |m, v| m | v.reads());
    let block = |b: &[Stmt]| {
      b.iter()
        .fold(Registers::EMPTY, |m, s| m | s.free_registers())
    };
    match self {
      Stmt::Set(l, r) => all(l) | all(r),
      Stmt::Call { expression, .. } => expression.reads(),
      Stmt::Return { values: v, .. } => all(v),
      Stmt::Break | Stmt::Label(_) | Stmt::Goto { .. } | Stmt::Empty => Registers::EMPTY,
      Stmt::Close { slots, .. } => *slots,
      Stmt::Locals(slots, b, ..) => block(b) & !*slots,
      Stmt::List(i, _, v) => slot(*i) | all(v),
      Stmt::If(c, a, b) => c.reads() | block(a) | block(b),
      Stmt::ElseIf(arms, tail) => arms
        .iter()
        .fold(block(tail), |m, (c, b)| m | c.reads() | block(b)),
      Stmt::For(i, v, b, _) => all(v) | (block(b) & !slot(*i)),
      Stmt::Each(i, n, v, b, _) => all(v) | (block(b) & !range(*i, *i + *n)),
      Stmt::While(a, c, b, ..) => block(a) | c.reads() | block(b),
      Stmt::Repeat(b, c, _, base) => block(b) | (c.reads() & !repeat_test_bindings(b, *base)),
    }
  }
}

// An until condition can read the iteration's final declarations.
// Those reads do not keep prior occupants of the same slots alive.
pub(crate) fn repeat_test_bindings(mut body: &[Stmt], base: Option<usize>) -> Registers {
  let mut bindings = Registers::EMPTY;
  while let Some(Stmt::Locals(slots, inner, end)) = body.last() {
    if !base.is_some_and(|base| bindings_reach_repeat_test(*slots, end, base)) {
      break;
    }
    bindings |= *slots;
    body = inner;
  }
  bindings
}

pub(crate) fn bindings_reach_repeat_test(
  slots: Registers,
  end: &LocalScopeEnd,
  base: usize,
) -> bool {
  matches!(end, LocalScopeEnd::Inferred | LocalScopeEnd::Shared)
    && slots & !Registers::below(base) == Registers::EMPTY
}

pub(super) fn retained_repeat_test_base(test: &Expr) -> Option<usize> {
  match test {
    Expr::RetainedLocal(slot) => Some(slot + 1),
    Expr::Unary(UnaryOp::Not | UnaryOp::MaterializedNot, operand) => {
      retained_repeat_test_base(operand)
    }
    _ => None,
  }
}

pub(crate) enum LayoutRecovery {
  Required,
  Retry,
}

pub(crate) struct Node<'a> {
  pub f: &'a NormalizedPrototype<'a>,
  // A jump that leaves a capture open can make the register layout
  // observable. Rendering must follow the same policy as this lift.
  pub optimization: crate::source::OptimizationLevel,
  pub layout_recovery: Option<LayoutRecovery>,
  // A literal operand can also overwrite the last reference to an object.
  // The simplified expression retains the constant index but not its pc.
  pub retained_strings: Vec<usize>,
  // End of the range in which an implicit call could still observe a release.
  pub(super) implicit_call_end: usize,
  pub body: Option<Vec<Stmt>>,
  pub children: Vec<Node<'a>>,
  pub cells: Registers,
  // Registers captured by child prototypes in the original instructions.
  pub captured: Registers,
  // Writes through any descendant invalidate a stable local alias.
  pub written_captures: Registers,
  pub(super) written_upvalues: Registers,
  pub(super) test_reservations: super::flow::TestReservations,
  pub has_explicit_close: bool,
  // Register level of a lexical block ending after the explicit return.
  pub return_scope: Option<usize>,
  pub entry_locals: Registers,
  pub parameter_names: super::names::ParameterNames<'a>,
  // A local in this function must leave these global accesses visible in
  // its own body and in every closure it encloses.
  pub globals: HashSet<&'a str>,
  pub has_checked_globals: bool,
  // A checked declaration can require a local or a captured _ENV.
  // The ordinary environment upvalue already has that name.
  pub environments: Vec<Capture>,
}

impl Node<'_> {
  pub fn readable_syntax(&self) -> bool {
    self.optimization == crate::source::OptimizationLevel::Readable
      || self.layout_recovery.is_some()
  }

  pub(crate) fn reserved_after_test(&self, test: usize) -> Registers {
    self.test_reservations.at(test)
  }

  pub fn can_declare(&self, captures: &[Capture], is_cell: impl Fn(usize) -> bool) -> bool {
    self.body.is_some()
      && !captures
        .iter()
        .any(|c| matches!(c, Capture::Local(r) if is_cell(*r)))
  }

  pub fn can_initialize(&self, stmt: &Stmt, slots: Registers) -> bool {
    let Stmt::Set(lhs, rhs) = stmt else {
      return false;
    };
    // A single result copied down from the next slot updated an
    // existing local. Moving the call down can expose a discarded
    // result to a later callback through a weak table.
    if matches!((lhs.as_slice(), rhs.as_slice()),
      ([Expr::Reg(dst)], [Expr::Call(.., base) | Expr::Method(.., base)]) if *base == dst + 1)
      && lhs
        .range()
        .is_some_and(|span| span.end < self.implicit_call_end)
    {
      return false;
    }
    slots != Registers::EMPTY
      && lhs.len() == slots.count()
      && lhs
        .iter()
        .all(|v| matches!(v, Expr::Reg(r) if slots.contains(*r)))
      && (rhs.iter().all(|v| v.reads() & slots == Registers::EMPTY)
        // A local function can capture its own name from its declaration.
        || matches!((&lhs[..], &rhs[..]), ([Expr::Reg(_)], [Expr::Closure { prototype: i, captures, .. }])
          if self.children[*i].can_declare(captures, |r| self.cells.contains(r))))
  }
}

impl Expr {
  // Moving a write past these expressions cannot delay a release
  // across a Lua callback. Equality with a primitive cannot dispatch
  // __eq. Ordering and arithmetic can still invoke a metamethod.
  pub(crate) fn callback_free(&self) -> bool {
    use Expr::*;
    match self {
      Reg(_) | RetainedLocal(_) | K(_) | Bool(_) | Nil | Up(_) | TableUpvalue(_) | Varargs => true,
      Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) => inner.callback_free(),
      Binary("and" | "or", a, b, None) => a.callback_free() && b.callback_free(),
      Binary("==" | "~=", ..) => self.comparison_operand().is_some_and(Expr::callback_free),
      _ => false,
    }
  }

  pub(crate) fn arithmetic_operands(&self) -> Option<(&Expr, &Expr)> {
    match self {
      Expr::Binary(op, left, right, _) if crate::bytecode::Arithmetic::opcode(op).is_some() => {
        Some((left, right))
      }
      _ => None,
    }
  }

  // All supported bytecode formats use nine-bit RK operands. Only
  // indexed constants can be immediate. A folded LOADBOOL or LOADNIL
  // literal came from a register even if its value looks constant.
  pub(crate) fn as_rk(&self) -> Option<Operand> {
    match self {
      Expr::Reg(r) | Expr::RetainedLocal(r) if *r < 256 => Some(Operand::Register(*r)),
      Expr::K(index) if *index < 256 => Some(Operand::Constant(*index)),
      _ => None,
    }
  }

  // Calls and constructors start at a fresh slot. A plain register
  // assignment, including a Lua 5.1 closure, has no such requirement.
  pub(crate) fn frame_base(&self) -> Option<usize> {
    match self {
      Expr::Call(.., base) | Expr::Method(.., base) | Expr::Table { base, .. } => Some(*base),
      Expr::Binary("..", _, _, base) => *base,
      _ => None,
    }
  }

  // Lua can call __eq for two tables or userdata. Comparing against a
  // scalar constant cannot do that. When the result is ignored, only the
  // other operand can have effects, even if that operand is itself a call.
  pub(crate) fn comparison_operand(&self) -> Option<&Expr> {
    use Expr::*;
    match self {
      Binary("==" | "~=", a, b, _) if matches!(**a, Nil | Bool(_) | K(_)) => Some(b),
      Binary("==" | "~=", a, b, _) if matches!(**b, Nil | Bool(_) | K(_)) => Some(a),
      _ => None,
    }
  }

  pub(crate) fn is_boolean(&self) -> bool {
    match self {
      Expr::Bool(_)
      | Expr::Unary(UnaryOp::Not | UnaryOp::MaterializedNot, _)
      | Expr::Binary("==" | "~=" | "<" | "<=" | ">" | ">=", _, _, _) => true,
      Expr::Binary("and" | "or", left, right, _) => left.is_boolean() && right.is_boolean(),
      _ => false,
    }
  }

  // Only direct fields can form a group of locals without debug lifetimes.
  pub(crate) fn binding_field(&self) -> Option<(&Expr, usize)> {
    use Expr::*;
    let Field(owner, key) = self else {
      return None;
    };
    let K(index) = **key else { return None };
    matches!(
      **owner,
      Reg(_) | RetainedLocal(_) | Up(_) | TableUpvalue(_) | Global(_)
    )
    .then_some((owner, index))
  }
}
