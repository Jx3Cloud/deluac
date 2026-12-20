//! Keep the test that consumed a value attached to its branch as operands fold.
use super::write::WriteOrigin;
use super::{binary, Expr, Lift, Stmt, UnaryOp};
use crate::bytecode::{jump_target, Op, Operation, Test, Word};
use crate::registers::{slot, Registers};
use std::ops::Range;

#[cfg(all(test, feature = "lua51"))]
mod tests;

#[derive(Clone, Debug)]
pub(crate) struct Condition {
  pub expr: Expr,
  origin: Option<Box<TestOrigin>>,
  // Even a synthetic guard from a bare jump can reserve stack space.
  storage: TestStorage,
}

// A test can release an older reference or keep a new result alive.
// A bare jump can bypass the instruction immediately after a test.
// Keep the final possible observer, including back edges through calls.
#[derive(Default)]
pub(super) struct TestObservations {
  pub frame: Option<ChoiceFrame>,
  pub writes: Vec<usize>,
  // Tests whose input survives lower writes on the way to a callback.
  pub results: Vec<usize>,
  pub last_observer: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct ReferenceFrame {
  // One past the highest slot that may still hold an object.
  pub top: u8,
  // An earlier callback on a path to this point could see a
  // callee's temporaries. Later code may determine their lifetime
  // by setting the stack size for the entire function.
  pub observed: bool,
  // Shrinking the frame only exposes a callee's slot when some of
  // its temporaries already overlap the caller.
  pub holds_temporary: bool,
  // Extending this frame by one slot would retain the first
  // temporary left by an earlier callee during a lookup.
  pub exposes_temporary: bool,
  // A later implicit call can inspect the full frame before new
  // arguments overwrite any of the callee's old temporaries.
  pub reaches_callback: bool,
  // An unread initializer can fix the base of a call or test operand.
  pub reserves_operand: bool,
  // A nil or boolean literal is tested above its destination and can
  // overwrite a temporary before a later callback.
  pub tests_literal: bool,
  // A direct nil or boolean operand still needs the original register
  // after the compiler has exhausted its constant operand range.
  pub requires_register: bool,
  // Test operands left in the caller's frame until the next explicit
  // call. A comparison may leave both operands there.
  pub guard_references: [Option<u8>; 2],
}

impl ReferenceFrame {
  // A later implicit call can observe a different value at this
  // slot, or a different frame size exposing a callee's temporary.
  pub(crate) fn observes_slot(self, slot: usize) -> bool {
    self.reaches_callback
      && (self.holds_temporary || self.exposes_temporary || usize::from(self.top) > slot)
  }

  // Adding a temporary can overwrite a reference before a lookup.
  // Removing one can shrink the frame seen by an earlier callback.
  pub(crate) fn observable_temporary(self) -> bool {
    self.observed || self.holds_temporary && self.reaches_callback
  }
}

// A condition may have to retain the function's original stack height.
// All positions are in the normalized instruction stream.
#[derive(Clone, Copy)]
pub(crate) struct ChoiceFrame {
  // A skipped suffix can set the height exposed to a callback after
  // a regular call. Merely testing an old local is insufficient.
  pub observes_temporary: bool,
  pub last_observer: usize,
  pub last_reservation: Option<usize>,
  pub last_reachable_reservation: Option<usize>,
}

impl ChoiceFrame {
  // Even an instruction in an unreachable arm can determine a function's
  // stack size. Keep it when no reachable instruction needs the space.
  pub(crate) fn skipped_reservation(self) -> Option<usize> {
    self
      .last_reservation
      .filter(|_| self.last_reachable_reservation.is_none())
  }
}

// A lookup can run user code before overwriting its destination.
// A discarded test may have to leave its result in that slot, or
// also retain the space above it used by the callee.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TestStorage {
  Discard,
  Result,
  Frame,
  // The space can belong to a test or to a statically skipped arm.
  // Retain the choice itself, even if its result can be predicted.
  Arms,
}

// Absence of a temporary and failure to prove its position allow
// different scope decisions. Only a direct test can borrow an arm's frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TestFrame {
  Direct,
  Temporary(usize),
  Unknown,
}

impl TestFrame {
  fn from_setup(written: Registers) -> Self {
    written.iter().next().map_or(Self::Direct, Self::Temporary)
  }

  fn merge(self, other: Self) -> Self {
    match (self, other) {
      (Self::Direct, frame) | (frame, Self::Direct) => frame,
      (a, b) if a == b => a,
      _ => Self::Unknown,
    }
  }
}

#[derive(Clone, Debug)]
struct TestOrigin {
  // The single-entry prefix in this prototype's normalized instruction
  // graph. Its exclusive end is the test, even for an empty prefix.
  setup: Range<usize>,
  // A folded producer can begin in an earlier block. Its instructions
  // belong to this test, but earlier unrelated statements do not.
  operand_start: usize,
  // The final test skips to this loop's exit over a separate break arm.
  terminal_break: bool,
  // A literal here clears an older value before a possible callback.
  retains_write: bool,
  // A literal at either end can be a jump with no LOADBOOL.
  // Keep the ends separate since a guard may start with a real
  // update but finish with a jump, or the other way around.
  leading_jump: bool,
  jump_literal: bool,
  explicit_skip: Option<usize>,
  // A test can read a named binding or a temporary. Keep liveness
  // independent of the definitions we discover during substitution.
  dead_inputs: Registers,
  // A tested value can also become the result on one path of an assignment.
  defined: Registers,
  // Later terms are lifted together with their setup. Their first written
  // slots are known even if the leading comparison uses only local operands.
  following: Vec<InlinedTest>,
}

#[derive(Clone, Debug)]
pub(super) struct InlinedTest {
  setup: Range<usize>,
  operand_start: usize,
  frame: TestFrame,
}

impl InlinedTest {
  pub(super) fn new(setup: Range<usize>, written: Registers) -> Self {
    Self {
      operand_start: setup.start,
      setup,
      frame: TestFrame::from_setup(written),
    }
  }
}

// Shared-arm recovery compares the computation, independently of its location.
impl PartialEq for Condition {
  fn eq(&self, other: &Self) -> bool {
    self.expr == other.expr
  }
}

impl std::ops::Deref for Condition {
  type Target = Expr;

  fn deref(&self) -> &Expr {
    &self.expr
  }
}

impl Condition {
  pub fn synthetic(expr: Expr) -> Self {
    Self {
      expr,
      origin: None,
      storage: TestStorage::Discard,
    }
  }

  pub(crate) fn later_term_reuses(&self, slot: usize) -> bool {
    // Removing a trailing literal leaves no operand to take its place.
    if matches!(&self.expr, Expr::Binary("and" | "or", _, right, _)
      if matches!(right.as_ref(), Expr::Nil | Expr::Bool(_) | Expr::K(_)))
    {
      return false;
    }
    self.origin.as_ref().is_some_and(|origin| {
      origin
        .following
        .iter()
        .any(|term| matches!(term.frame, TestFrame::Temporary(r) if r == slot))
    })
  }

  pub fn prepared_inputs(&self) -> Registers {
    self
      .origin
      .as_ref()
      .map_or(Registers::EMPTY, |site| site.dead_inputs & site.defined)
  }

  pub(super) fn write_origin(&self, result: usize, arms: [&[Stmt]; 2]) -> Option<WriteOrigin> {
    let site = self.origin.as_ref()?;
    let first = site.operand_start;
    let mut end = site.setup.end + 2;
    // A value left live by a test can supply an in-place result without
    // being a temporary on both outgoing edges of the original branch.
    let mut inputs = site.defined & (site.dead_inputs | slot(result));
    for term in &site.following {
      end = term.setup.end + 2;
      if let TestFrame::Temporary(base) = term.frame {
        inputs |= slot(base);
      }
    }
    for arm in arms {
      if let [Stmt::Set(targets, values)] = arm {
        if let Some(range) = targets.range() {
          end = end.max(range.end);
        }
        // A skipped arm can reserve a temporary above the updated
        // local even after the arm becomes a single operand.
        let frame = targets
          .temporary_base(values)
          .or_else(|| match values.as_slice() {
            [value] => value.frame_base(),
            _ => None,
          });
        if let Some(base) = frame.filter(|&base| base > result) {
          inputs |= slot(base);
        }
      }
    }
    Some(WriteOrigin {
      instructions: first..end,
      inputs,
    })
  }

  pub fn setup(&self) -> Option<&Range<usize>> {
    Some(&self.origin.as_ref()?.setup)
  }

  pub(super) fn absorb_producer(&mut self, producer: &Range<usize>, outputs: Registers) {
    if let Some(site) = &mut self.origin {
      if site.operand_start == producer.end {
        site.operand_start = producer.start;
        // A folded short-circuit value can have different producers
        // on its incoming edges. Only the result proven by substitution
        // belongs to the test. The arm's other writes remain private.
        site.defined |= outputs & site.dead_inputs;
      }
    }
  }

  // A syntactic negation only reverses the branch direction.
  // A materialized NOT has its own result.
  pub(crate) fn tested_value(&self) -> &Expr {
    match &self.expr {
      Expr::Unary(UnaryOp::Not, arg) => arg,
      value => value,
    }
  }

  // A comparison consumes its operand as a value. Even the short
  // path of a logical operand must produce that value. Dropping the
  // comparison can still leave a write on every path to this test.
  pub(crate) fn compared_value(&self) -> Option<&Expr> {
    self.expr.comparison_operand().filter(|value| {
      matches!(
        value,
        Expr::Binary("and" | "or", ..) | Expr::Unary(UnaryOp::MaterializedNot, _)
      )
    })
  }

  pub(crate) fn retains_write(&self) -> bool {
    self.origin.as_ref().is_some_and(|site| site.retains_write)
  }

  pub(crate) fn observed_result(&self) -> bool {
    self.storage != TestStorage::Discard
  }

  // A syntactic negation can be absorbed by the test. A second
  // negation or an actual NOT opcode writes a boolean to the slot.
  pub(crate) fn retains_negation(&self) -> bool {
    fn tested(expr: &Expr) -> bool {
      match expr {
        Expr::Binary("and" | "or", left, right, _) => tested(left) || tested(right),
        Expr::Unary(UnaryOp::MaterializedNot, _) => true,
        Expr::Unary(UnaryOp::Not, inner) => matches!(
          **inner,
          Expr::Unary(UnaryOp::Not | UnaryOp::MaterializedNot, _)
        ),
        _ => false,
      }
    }
    (self.observed_result() || self.retains_write()) && tested(&self.expr)
  }

  pub(super) fn mark_jump_literal(&mut self, lift: &Lift<'_>) {
    if let Some(origin) = &mut self.origin {
      origin.jump_literal = true;
    }
    if let Some(tests) = &lift.retained_tests {
      if self.last_test().is_some_and(|pc| pc < tests.last_observer) {
        self.storage = self.storage.max(TestStorage::Result);
      }
    }
  }

  pub(crate) fn jump_literal(&self) -> bool {
    self.origin.as_ref().is_some_and(|o| o.jump_literal)
  }

  pub(crate) fn retain_frame(&mut self) {
    self.storage = self.storage.max(TestStorage::Frame);
  }

  pub(crate) fn retains_frame(&self) -> bool {
    self.storage >= TestStorage::Frame
  }

  pub(crate) fn retain_arms(&mut self) {
    self.storage = TestStorage::Arms;
  }

  pub(crate) fn retains_arms(&self) -> bool {
    self.storage == TestStorage::Arms
  }

  // A short-circuit jump can skip the final term entirely. Observations
  // at earlier tests still apply when simplifying the whole condition.
  pub(crate) fn test_positions(&self) -> impl Iterator<Item = usize> + '_ {
    self.origin.iter().flat_map(|site| {
      std::iter::once(site.setup.end).chain(site.following.iter().map(|term| term.setup.end))
    })
  }

  pub(crate) fn last_test(&self) -> Option<usize> {
    let site = self.origin.as_ref()?;
    Some(
      site
        .following
        .last()
        .map_or(site.setup.end, |term| term.setup.end),
    )
  }

  pub(crate) fn jump_target(&self, code: &[Word]) -> Option<usize> {
    let jump = self.last_test()? + 1;
    if code.get(jump)?.op != Op::Jmp {
      return None;
    }
    jump_target(code, jump)
  }

  pub(super) fn mark_explicit_skip(&mut self, pc: usize) {
    if let Some(origin) = self.origin.as_mut() {
      origin.explicit_skip = Some(pc);
    }
  }

  // This jump is carried by the test itself. A terminal break, in
  // contrast, is a layout hint and still needs a Break in the arm.
  pub fn explicit_skip(&self) -> Option<usize> {
    self.origin.as_ref()?.explicit_skip
  }

  // The reserved jump skips precisely the lexical else. After scope
  // recovery the two arms already encode that edge. The renderer's
  // private resume label has no other predecessors.
  pub(crate) fn use_lexical_else(&mut self) {
    if let Some(site) = self.origin.as_mut() {
      site.explicit_skip = None;
    }
  }

  pub fn has_terminal_break(&self) -> bool {
    self
      .origin
      .as_ref()
      .is_some_and(|origin| origin.terminal_break)
  }

  // Include the paired jump. A single logical term can contain a whole
  // disjunction, while split terms require a one-to-one correspondence.
  pub fn term_instructions(&self, index: usize, count: usize) -> Option<Range<usize>> {
    let origin = self.origin.as_ref()?;
    if count == 1 && index == 0 {
      return Some(origin.operand_start..self.last_test()? + 2);
    }
    if count != origin.following.len() + 1 {
      return None;
    }
    if index == 0 {
      return Some(origin.operand_start..origin.setup.end + 2);
    }
    let term = origin.following.get(index - 1)?;
    Some(term.operand_start..term.setup.end + 2)
  }

  // An "and" term may hide an entire disjunction. Only pair later terms
  // with instructions when the operands still map one-to-one to tests.
  pub fn term_setup(&self, term: usize, count: usize) -> Option<&Range<usize>> {
    if term == 0 {
      return self.setup();
    }
    let following = &self.origin.as_ref()?.following;
    if following.len() + 1 != count {
      return None;
    }
    Some(&following.get(term - 1)?.setup)
  }

  // The first direct test always enters the second. Its setup can
  // include a different local's initializer. Move the origin as well
  // so later frame checks use the surviving operand's actual slots.
  pub(super) fn drop_first_test(&mut self, lift: &Lift<'_>) -> Option<()> {
    if !self.first_test_is_direct() {
      return None;
    }
    let origin = self.origin.as_mut()?;
    let Expr::Binary("and" | "or", _, right, None) = &mut self.expr else {
      return None;
    };
    if origin.following.is_empty() {
      return None;
    }
    let next = origin.following.remove(0);
    (origin.defined, origin.dead_inputs) = lift.test_inputs(next.setup.clone());
    origin.leading_jump = matches!(lift.ins(next.setup.end), Some((Op::Jmp, ..)));
    origin.setup = next.setup;
    origin.operand_start = next.operand_start;
    self.expr = std::mem::replace(right, Expr::Nil);
    Some(())
  }

  // Use for rewrites that preserve the order of the original tests.
  pub fn map_expr(mut self, transform: impl FnOnce(Expr) -> Expr) -> Self {
    self.expr = transform(self.expr);
    self
  }

  pub fn and(self, right: Self) -> Self {
    self.join("and", right)
  }

  pub fn or(self, right: Self) -> Self {
    self.join("or", right)
  }

  fn join(mut self, op: &'static str, right: Self) -> Self {
    let frame = right.first_frame(right.reads());
    self.storage = self.storage.max(right.storage);
    if let (Some(first), Some(next)) = (&mut self.origin, right.origin) {
      first.terminal_break = next.terminal_break;
      first.retains_write |= next.retains_write;
      first.jump_literal = next.jump_literal;
      first.explicit_skip = next.explicit_skip;
      first.following.push(InlinedTest {
        setup: next.setup,
        operand_start: next.operand_start,
        frame,
      });
      first.following.extend(next.following);
    } else {
      // A synthetic operand has no test to pair with this expression.
      self.origin = None;
    }
    self.expr = binary(op, self.expr, right.expr);
    self
  }

  // Comparisons can encode a constant directly in an RK operand only
  // for the first 256 constants. A truth test always needs a register.
  fn first_test_is_direct(&self) -> bool {
    let mut first = &self.expr;
    while let Expr::Binary("and" | "or", left, ..) | Expr::Unary(UnaryOp::Not, left) = first {
      first = left;
    }
    match first {
      Expr::Binary("==" | "~=" | "<" | "<=" | ">" | ">=", a, b, _) => {
        a.as_rk().is_some() && b.as_rk().is_some()
      }
      Expr::Reg(_) | Expr::RetainedLocal(_) => true,
      // A bare literal jump consumes no temporary. Its skipped
      // operands and the arm can still locate the first free slot.
      Expr::Bool(_) => self.origin.as_ref().is_some_and(|site| site.leading_jump),
      _ => false,
    }
  }

  // A producer may have initialized a named local. Only after substitution
  // can we tell whether the expression still reads that binding.
  fn first_frame(&self, reads: Registers) -> TestFrame {
    if self.first_test_is_direct() || self.origin.is_none() && matches!(self.expr, Expr::Bool(_)) {
      return TestFrame::Direct;
    }
    (self.prepared_inputs() & !reads)
      .iter()
      .next()
      .map_or(TestFrame::Unknown, TestFrame::Temporary)
  }

  // Every term starts above the same active locals. A disagreement can
  // indicate two nested loops whose back edges have the same target.
  fn shared_frame(&self, mut frame: TestFrame, reads: Registers) -> TestFrame {
    if let Some(origin) = &self.origin {
      for term in &origin.following {
        frame = frame.merge(term.frame);
      }
    }
    match frame {
      TestFrame::Temporary(r) if reads & !Registers::below(r) != Registers::EMPTY => {
        TestFrame::Unknown
      }
      _ => frame,
    }
  }

  pub(super) fn include_setup(&mut self, start: usize, written: Registers) -> TestFrame {
    if let Some(site) = &self.origin {
      self.absorb_producer(&(start..site.setup.end), written);
    }
    self.shared_frame(TestFrame::from_setup(written), self.reads())
  }

  fn frame(&self) -> TestFrame {
    let reads = self.reads();
    self.shared_frame(self.first_frame(reads), reads)
  }

  pub fn can_use_arm_frame(&self) -> bool {
    self.frame() == TestFrame::Direct
  }

  pub fn temporary_base(&self) -> Option<usize> {
    match self.frame() {
      TestFrame::Temporary(base) => Some(base),
      _ => None,
    }
  }
}

impl Lift<'_> {
  pub(super) fn condition(&self, pc: usize, expr: Expr) -> Condition {
    self.condition_with_terms(pc, expr, Vec::new())
  }

  pub(super) fn condition_with_terms(
    &self,
    pc: usize,
    expr: Expr,
    following: Vec<InlinedTest>,
  ) -> Condition {
    let setup = self
      .blocks
      .as_ref()
      .and_then(|blocks| blocks.test_setup(pc))
      .unwrap_or(pc..pc);
    let (defined, dead_inputs) = self.test_inputs(setup.clone());
    let last = following.last().map_or(pc, |term| term.setup.end);
    let mut storage = TestStorage::Discard;
    let mut retains_write = false;
    if let Some(retained) = &self.retained_tests {
      for at in std::iter::once(pc).chain(following.iter().map(|term| term.setup.end)) {
        storage = storage.max(self.test_storage(at, last));
        retains_write |= retained.writes.binary_search(&at).is_ok();
      }
    }
    let inputs = defined & dead_inputs;
    let frame = if !following.is_empty()
      && matches!(&expr, Expr::Binary("and", _, value, _) if matches!(**value, Expr::Bool(false)))
    {
      // A loaded false can reuse a temporary from the comparison.
      match self.ins(pc + 2) {
        Some((Op::LoadBool, r, ..)) if inputs.contains(r) => Some(r),
        _ => inputs.iter().next(),
      }
    } else {
      self
        .literal_test_base(pc, inputs)
        .or_else(|| match self.ins(pc) {
          Some((Op::Test, r, ..)) if !following.is_empty() && inputs.contains(r) => Some(r),
          _ => None,
        })
    };
    let observed = self
      .retained_tests
      .as_ref()
      .is_some_and(|tests| tests.frame.is_some());
    let shared = observed && !following.is_empty();
    let mut condition = Condition {
      expr,
      storage,
      origin: Some(Box::new(TestOrigin {
        setup,
        operand_start: pc,
        terminal_break: self.terminal_break_layout(pc, last).is_some(),
        retains_write,
        leading_jump: matches!(self.ins(pc), Some((Op::Jmp, ..))),
        jump_literal: false,
        explicit_skip: None,
        dead_inputs,
        defined,
        following,
      })),
    };
    // A tested boolean at the join identifies the first temporary.
    // Otherwise a later operand can establish it even if the first
    // test only reads locals. Preserve the bindings below that slot.
    let conditional = observed.then(|| self.joined_boolean_slot(last)).flatten();
    let common = || shared.then(|| condition.temporary_base()).flatten();
    if let Some(slot) = conditional.or(frame).or_else(common) {
      super::guards::reserve_condition_inputs(&mut condition.expr, slot);
    }
    condition
  }

  fn joined_boolean_slot(&self, pc: usize) -> Option<usize> {
    let (Op::LoadBool, dst, ..) = self.ins(pc + 2)? else {
      return None;
    };
    let (Op::Test, src, ..) = self.ins(pc + 3)? else {
      return None;
    };
    (src == dst
      && self.plain_jump_target(pc + 1)? == pc + 5
      && self.plain_jump_target(pc + 4)? == pc + 5)
      .then_some(dst)
  }

  // A final else break between a jump over its arm and the while
  // back edge. The jump over the arm can be forwarded to the header.
  fn terminal_break_layout(&self, first: usize, last: usize) -> Option<()> {
    let exit = self.plain_jump_target(last + 1)?;
    let over = exit.checked_sub(3)?;
    if over < last + 2 || self.plain_jump_target(over + 1)? != exit {
      return None;
    }
    let head = self.unconditional_back_edge(over + 2)?;
    let skip = self.plain_jump_target(over)?;
    (head <= first && (skip == head || skip == over + 2)).then_some(())
  }

  // A short-circuit test can reuse a temporary before control
  // reaches either arm, even if the next test folds away.
  pub(super) fn literal_test_base(&self, pc: usize, inputs: Registers) -> Option<usize> {
    if self.plain_jump_target(pc + 1) == Some(pc + 2) {
      let after = if self.ins(pc + 2)?.0.is_test() {
        if matches!(self.ins(pc + 4), Some((Op::Return, ..))) {
          self.plain_jump_target(pc + 3)?
        } else {
          pc + 4
        }
      } else {
        pc + 2
      };
      if let Some(next) = self.graph.value_destination(after) {
        match self.graph.at(pc)?.operation {
          Operation::Test(Test::Compare { .. }) if inputs.contains(next) => return Some(next),
          Operation::Test(Test::Truth { register, .. })
            if self.retained_tests.is_some()
              && inputs.contains(register)
              && register + 1 == next =>
          {
            return Some(next)
          }
          _ => {}
        }
      }
    }
    match self.ins(pc + 2)? {
      (Op::LoadBool, r, ..) if inputs.contains(r) => {
        matches!(self.ins(pc + 3), Some((Op::Test, tested, ..)) if r == tested).then_some(r)
      }
      // Lua 5.1 can jump on a literal without loading it. A copy
      // below the final operand is a local, as a comparison can
      // read the source register directly.
      (op, ..)
        if self.f.compiler.may_jump_on_true_literal
          && (op == Op::Jmp || self.plain_jump_target(pc + 1) == Some(pc + 2)) =>
      {
        let r = self.graph.value_destination(pc.checked_sub(1)?)?;
        let (Op::Move, dst, src, ..) = self.ins(pc.checked_sub(2)?)? else {
          return None;
        };
        (dst + 1 == r && src < dst && inputs.contains(dst) && inputs.contains(r)).then_some(r)
      }
      _ => None,
    }
  }

  fn test_inputs(&self, setup: Range<usize>) -> (Registers, Registers) {
    let pc = setup.end;
    let Some(test) = self.graph.at(pc) else {
      return (Registers::EMPTY, Registers::EMPTY);
    };
    let defined = self.graph.linear_writes(setup).unwrap_or(Registers::EMPTY)
      & test.flow.reads
      & !self.captured_at(pc);
    (defined, self.dead_test_inputs(pc, test.flow.reads))
  }
}
