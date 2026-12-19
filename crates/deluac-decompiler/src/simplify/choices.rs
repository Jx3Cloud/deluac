//! Fold branches into value expressions when the selected value and return arity are preserved.
use super::suffix::SuffixEdit;
use crate::func::Constant;
use crate::ir::results::AnalyzeRegisterResult;
use crate::ir::{binary, invert_guard, shared_choice, Condition, Expr, Stmt, UnaryOp};
use crate::pass::{Analyze, Plan, Transform};
use crate::registers::{range, slot as bit, Registers as Live};
use crate::source::OptimizationLevel;
use Expr::*;

mod actions;
mod adjacent;
mod exits;
pub(crate) use exits::trim_final_returns;
mod guards;
mod iteration;
mod loops;
mod results;
mod transfers;
mod unused;
mod values;

pub(super) use unused::{discardable, outcome};

use values::{readable_choice, retained_value, ChoiceSite};

// At a join, each path must reduce to one scalar result. Work on
// copies so a failed fold leaves the original statements available.
pub(crate) struct PlanChoiceArm<'a> {
  pub constants: &'a [Constant],
  pub captured: Live,
  pub parameters: Live,
  pub live: Live,
  pub optimization: OptimizationLevel,
}

fn copy_assignments(stmts: &[Stmt]) -> Option<Vec<Stmt>> {
  let mut tables = Live::EMPTY;
  stmts
    .iter()
    .map(|s| match s {
      Stmt::Set(to, from) => {
        match to.as_slice() {
          [Reg(dst)] => {
            tables &= !bit(*dst);
            if s.table_destination() == Some(*dst) {
              tables |= bit(*dst);
            }
          }
          // Constructor stores can be folded along with the value.
          // Only copy writes to tables allocated in this setup.
          [Field(owner, _)] if matches!(owner.as_ref(), Reg(r) if tables.contains(*r)) => {}
          _ => return None,
        }
        Some(Stmt::Set(to.clone(), from.clone()))
      }
      Stmt::List(owner, offset, values) if tables.contains(*owner) => {
        Some(Stmt::List(*owner, *offset, values.clone()))
      }
      Stmt::If(test, yes, no) => {
        tables = Live::EMPTY;
        Some(Stmt::If(
          test.clone(),
          copy_assignments(yes)?,
          copy_assignments(no)?,
        ))
      }
      _ => None,
    })
    .collect()
}

impl Plan<&[Stmt]> for PlanChoiceArm<'_> {
  type Output = Option<(usize, Expr)>;

  fn plan(&self, arm: &[Stmt]) -> Self::Output {
    if let [stmt] = arm {
      if let Some((dst, value)) = AnalyzeRegisterResult.analyze(stmt) {
        return Some((dst, value.clone()));
      }
    }
    let mut body = copy_assignments(arm)?;
    let pins = self.captured | super::captures(arm);
    let settings =
      super::Simplification::new(self.constants, pins, self.parameters, self.optimization);
    super::simplify(&mut body, self.live, Live::EMPTY, pins, &settings);
    let [stmt] = body.as_slice() else { return None };
    AnalyzeRegisterResult
      .analyze(stmt)
      .map(|(result, value)| (result, value.clone()))
      .or_else(|| retained_fallback(stmt))
  }
}

// In "condition and x or fallback" assigned to x, both failed
// tests lead to the same assignment. The other path leaves x intact.
fn retained_fallback(stmt: &Stmt) -> Option<(usize, Expr)> {
  let Stmt::If(guard, yes, no) = stmt else {
    return None;
  };
  let Binary("or", first, last, _) = &guard.expr else {
    return None;
  };
  let (Unary(UnaryOp::Not, value), [assign], []) = (last.as_ref(), yes.as_slice(), no.as_slice())
  else {
    return None;
  };
  let (dst, fallback) = AnalyzeRegisterResult.analyze(assign)?;
  if !matches!(value.as_ref(), Reg(r) | RetainedLocal(r) if *r == dst) {
    return None;
  }
  let tested = binary(
    "and",
    invert_guard(first.as_ref().clone()),
    value.as_ref().clone(),
  );
  Some((dst, binary("or", tested, fallback.clone())))
}

impl PlanChoiceArm<'_> {
  // Both lifts end at the same join and the second arm begins inside the
  // first. A matching inner arm therefore represents one continuation.
  pub fn shared_branch(&self, condition: Condition, mut arm: Vec<Stmt>, shared: Vec<Stmt>) -> Stmt {
    if self.optimization != OptimizationLevel::Roundtrip
      || shared.is_empty()
      || crate::ir::has_free_break(&arm)
    {
      return Stmt::If(condition, arm, shared);
    }
    let Some((Stmt::If(test, yes, no), setup)) = arm.split_last_mut() else {
      return Stmt::If(condition, arm, shared);
    };
    if *no != shared && *yes != shared {
      return Stmt::If(condition, arm, shared);
    }
    let live = super::before(yes, self.live, self.live) | super::before(no, self.live, self.live);
    let captures = super::captures(yes) | super::captures(no);
    if let Some(test) = self.fold_guard_setup(setup, test, live, captures) {
      // Preserve the physical arm order of the final predicate. If
      // it falls through to the shared block, the first predicate
      // jumps over it on the other path (a disjunction).
      let shared_first = *yes == shared;
      let (test, branch) = if *no == shared {
        (test, std::mem::take(yes))
      } else {
        (test.map_expr(invert_guard), std::mem::take(no))
      };
      let condition = condition.and(test);
      return if shared_first || branch.is_empty() {
        Stmt::If(condition.map_expr(invert_guard), shared, branch)
      } else {
        Stmt::If(condition, branch, shared)
      };
    }
    // A local introduced by the first guard can be needed by the next.
    // End that scope with a break and emit the shared path exactly once.
    if *no == shared && !yes.is_empty() && !matches!(yes.last(), Some(Stmt::Return { .. })) {
      yes.push(Stmt::Break);
      no.clear();
      let mut body = vec![Stmt::If(condition, arm, vec![])];
      body.extend(shared);
      return Stmt::Repeat(body, Condition::synthetic(Bool(true)), None, None);
    }
    Stmt::If(condition, arm, shared)
  }

  pub fn fold_guard_setup(
    &self,
    setup: &[Stmt],
    test: &Condition,
    live: Live,
    captures: Live,
  ) -> Option<Condition> {
    if setup.is_empty() {
      return Some(test.clone());
    }
    let mut body = copy_assignments(setup)?;
    body.push(Stmt::If(test.clone(), vec![], vec![]));
    let pins = self.captured | captures | super::captures(&body);
    let settings =
      super::Simplification::new(self.constants, pins, self.parameters, self.optimization);
    super::simplify(&mut body, live, Live::EMPTY, pins, &settings);
    let [Stmt::If(test, yes, no)] = body.as_slice() else {
      return None;
    };
    (yes.is_empty() && no.is_empty()).then(|| test.clone())
  }

  pub fn shared_fallback(&self, test: &Expr, yes: &[Stmt], no: &[Stmt]) -> Option<Stmt> {
    let (dst, full) = self.plan(yes)?;
    let (other, right) = self.plan(no)?;
    if dst != other {
      return None;
    }
    Some(Stmt::assign(
      vec![Reg(dst)],
      vec![shared_choice(test, &full, &right, true)?],
    ))
  }
}

// In "test and nil or value", both outcomes lead straight to the
// fallback. Keep the test with the argument or record that consumes it.
pub(super) struct FoldNilFallbackGuard;

impl Transform<(&Stmt, SuffixEdit<'_>)> for FoldNilFallbackGuard {
  type Output = bool;

  fn apply(&self, (statement, mut suffix): (&Stmt, SuffixEdit<'_>)) -> bool {
    let Stmt::If(test, yes, no) = statement else {
      return false;
    };
    if !no.is_empty() {
      return false;
    }
    let Some(consumer) = suffix.consumer() else {
      return false;
    };
    // Earlier list operands remain in their original slots until
    // SETLIST. A single-result call in the next slot may have a
    // short-circuit prefix whose true and false exits both reach it.
    if let Stmt::List(owner, _, values) = consumer.statement {
      let Some((last, prefix)) = values.split_last_mut() else {
        return false;
      };
      if !matches!(last, Call(.., base) | Method(.., base) if *base == *owner + 1 + prefix.len())
        || !prefix
          .iter()
          .zip(*owner + 1..)
          .all(|(value, slot)| matches!(value, Reg(r) if *r == slot))
      {
        return false;
      }
      let mut condition = test.expr.clone();
      let mut nested = yes.as_slice();
      while let [Stmt::If(inner, left, right)] = nested {
        if !right.is_empty() {
          return false;
        }
        condition = binary("and", condition, inner.expr.clone());
        nested = left;
      }
      if !nested.is_empty() {
        return false;
      }
      let fallback = std::mem::replace(last, Nil);
      *last = binary("or", binary("and", condition, Nil), fallback);
      return true;
    }
    if !yes.is_empty() {
      return false;
    }
    let value = match consumer.statement {
      // The prefix operands of a concatenation can be loaded before
      // the guard. Keep their evaluation order and wrap just the next
      // operand, even if the concatenation becomes a method receiver.
      Stmt::Set(_, from) if matches!(from.as_slice(), [Binary("..", ..)]) => {
        let [Binary("..", left, rest, Some(base))] = from.as_mut_slice() else {
          return false;
        };
        let Reg(tested) = test.expr else {
          return false;
        };
        if !matches!(left.as_ref(), Reg(r) if r == base) || tested <= *base {
          return false;
        }
        let mut part = rest.as_mut();
        for expected in *base + 1..tested {
          let Binary("..", first, more, None) = part else {
            return false;
          };
          if !matches!(first.as_ref(), Reg(r) if *r == expected) {
            return false;
          }
          part = more.as_mut();
        }
        match part {
          Binary("..", first, _, None) => first.as_mut(),
          value => value,
        }
      }
      Stmt::Set(to, from) => {
        // A record's value uses the slot immediately above the table.
        let ([Field(table, key)], [value @ (Field(..) | Binary("or", ..))]) =
          (to.as_slice(), from.as_mut_slice())
        else {
          return false;
        };
        if !matches!((table.as_ref(), key.as_ref(), &test.expr), (Reg(owner), K(_), Reg(slot)) if *slot == *owner + 1)
        {
          return false;
        }
        value
      }
      Stmt::Call {
        expression: Call(callee, args, base),
        ..
      } if matches!(callee.as_ref(), Reg(r) if r == base) => {
        // Earlier operands still refer to their respective argument slots.
        let Some((_, value)) = args
          .iter_mut()
          .enumerate()
          .find(|(i, arg)| !matches!(arg, Reg(r) if *r == *base + 1 + *i))
        else {
          return false;
        };
        value
      }
      _ => return false,
    };
    // A trailing spread must keep its original result count.
    if matches!(value, Spread(_)) {
      return false;
    }
    let guard = binary("and", test.expr.clone(), Nil);
    *value = binary("or", guard, std::mem::replace(value, Nil));
    true
  }
}

// Recover lazy value expressions while retaining explicit scalar assignments.
pub(super) struct PlanAssignedChoice<'a> {
  pub reference_frames: &'a [crate::ir::ReferenceFrame],
  pub literals: &'a [Constant],
  pub pins: Live,
  pub parameters: Live,
  pub optimization: OptimizationLevel,
}

fn assignment(arm: &[Stmt]) -> Option<(usize, &Expr)> {
  let [statement] = arm else {
    return None;
  };
  AnalyzeRegisterResult.analyze(statement)
}

// A test above an existing local can leave a lookup or call result
// there on either edge. A logical initializer or a shared write can
// reuse that slot before the next callback.
fn observed_operand(test: &Condition, dst: usize, frames: &[crate::ir::ReferenceFrame]) -> bool {
  (test.prepared_inputs() & !Live::below(dst + 1) != Live::EMPTY
    || test.temporary_base().is_some_and(|r| r > dst))
    && test.test_positions().any(|pc| {
      frames
        .get(pc)
        .is_some_and(|frame| frame.reaches_callback && usize::from(frame.top) > dst + 1)
    })
}

impl Plan<(&Condition, &[Stmt], &[Stmt])> for PlanAssignedChoice<'_> {
  type Output = Option<Stmt>;

  fn plan(&self, (condition, yes, no): (&Condition, &[Stmt], &[Stmt])) -> Self::Output {
    let arms = [yes, no];
    let test = &condition.expr;
    let Self {
      literals,
      pins,
      parameters,
      optimization,
      reference_frames,
    } = *self;
    let (dst, yes) = assignment(yes)?;
    let unchanged = Reg(dst);
    let keeps_dst = no.is_empty();
    let no = match assignment(no) {
      Some((other, value)) if other == dst => value,
      // A test of a different register followed by a copy is an explicit
      // branch. Folding it would introduce a TESTSET for the destination.
      None if keeps_dst && test.reads().contains(dst) && pins & bit(dst) == Live::EMPTY => {
        &unchanged
      }
      _ => return None,
    };
    if optimization == OptimizationLevel::Readable
      && observed_operand(condition, dst, reference_frames)
    {
      return None;
    }
    // When both paths reach the same fallback, the test of a constructor
    // or closure belongs to the outer "and ... or ..." expression.
    // Preserve that test exactly once.
    let yes = match yes {
      Binary("or", first, second, _)
        if !keeps_dst
          && matches!(first.as_ref(), Table { .. } | Closure { .. })
          && second.as_ref() == no =>
      {
        first.as_ref()
      }
      _ => yes,
    };
    // A fallback built above the destination was assigned to an existing local.
    if optimization == OptimizationLevel::Roundtrip
      && keeps_dst
      && !parameters.contains(dst)
      && matches!(yes, Table { base, .. } if *base > dst)
    {
      return None;
    }
    // A branch can explicitly copy the tested local into a lower
    // destination while its sibling calls a function above both slots.
    // Keep that MOVE separate from the TEST.
    if optimization == OptimizationLevel::Roundtrip
      && matches!((test, yes, no),
        (Reg(source) | RetainedLocal(source), Reg(value) | RetainedLocal(value),
          Call(_, _, base) | Method(_, _, _, base))
          if *source > dst && source == value && base > source)
    {
      return None;
    }
    let value = if let Some(value) = retained_value(test, yes, no, optimization) {
      value
    } else if keeps_dst
      || optimization == OptimizationLevel::Roundtrip && matches!((yes, no), (Bool(_), Bool(_)))
    {
      return None;
    } else if let Some(value) = match optimization {
      OptimizationLevel::Roundtrip => {
        values::boolean_choice(test, yes, no, ChoiceSite::RoundtripAssignment)
      }
      OptimizationLevel::Readable => {
        // A literal choice tests its first constant in a temporary.
        // A boolean conversion also stages its first NOT above the
        // destination. Direct assignments can preserve a reference
        // there until the next lookup, or keep the frame smaller.
        if yes.callback_free()
          && no.callback_free()
          && condition
            .last_test()
            .and_then(|pc| reference_frames.get(pc))
            .is_some_and(|frame| {
              frame.observable_temporary()
                || frame.reaches_callback && usize::from(frame.top) > dst + 1
            })
        {
          return None;
        }
        readable_choice(test, yes, no, literals, ChoiceSite::Assignment)
      }
    } {
      value
    } else if matches!(yes, Table { .. } | Closure { .. }) {
      // In "condition and function() ... end or fallback", Lua tests
      // the closure even though the result is always truthy. A direct
      // branch assignment has no such test.
      if optimization == OptimizationLevel::Roundtrip
        && matches!(yes, Closure { tested: false, .. })
      {
        return None;
      }
      if optimization == OptimizationLevel::Roundtrip
        && matches!(yes, Table { copied_to: Some(slot), .. } if *slot == dst)
      {
        // Folding these assignments introduces a truth test for the
        // constructor instead of copying its value directly into the local.
        return None;
      }
      // Constructors can reach this pass before they form a single operand.
      binary("or", binary("and", test.clone(), yes.clone()), no.clone())
    } else {
      return None;
    };
    Some(Stmt::assigned_choice(dst, value, condition, arms))
  }
}

// After recovering declarations, a fresh local can still have one
// scalar write on each path. A direct test can include comparisons
// with literals, but must not invoke callbacks or need another slot.
pub(crate) fn assigned_initializer(
  stmt: &Stmt,
  slot: usize,
  constants: &[Constant],
) -> Option<Expr> {
  let Stmt::If(test, yes, no) = stmt else {
    return None;
  };
  if test.observed_result()
    || test.retains_write()
    || test.explicit_skip().is_some()
    || !test.callback_free()
    || !test.can_use_arm_frame()
  {
    return None;
  }
  fn scalar(arm: &[Stmt], slot: usize) -> Option<&Expr> {
    let [Stmt::Set(to, values)] = arm else {
      return None;
    };
    let [value] = values.as_slice() else {
      return None;
    };
    (to.as_slice() == [Reg(slot)]
      && to.attributes.is_empty()
      && !to.declares_globals
      && to.declaration.is_none()
      && value.inert())
    .then_some(value)
  }
  let a = scalar(yes, slot)?;
  let b = scalar(no, slot)?;
  let value = retained_value(test, a, b, OptimizationLevel::Readable)
    .or_else(|| readable_choice(test, a, b, constants, ChoiceSite::Assignment))?;
  super::readability::compact_result(&value, constants).then_some(value)
}

// Returning a call or varargs can expose zero, one, or many values. A Lua
// logical operator always returns one. Only fold arms with fixed arity.
fn returned_value(arm: &[Stmt]) -> Option<&Expr> {
  let [Stmt::Return { values, .. }] = arm else {
    return None;
  };
  let [value] = &values[..] else { return None };
  (!matches!(value, Spread(_))).then_some(value)
}

// In a branch only truthiness is observed. This also holds for both sides
// of a logical operator in that branch, but a comparison or call can observe
// the operand's actual type, so stop there.
struct NormalizeTest {
  readable: bool,
}

impl Transform<&mut Expr> for NormalizeTest {
  type Output = ();

  fn apply(&self, test: &mut Expr) {
    if self.readable {
      if let Unary(op @ UnaryOp::MaterializedNot, _) = test {
        *op = UnaryOp::Not;
      }
    }
    match test {
      Unary(UnaryOp::Not, inner) => {
        self.apply(inner);
        if let Unary(UnaryOp::Not, value) = &mut **inner {
          *test = std::mem::replace(&mut **value, Nil);
        } else if self.readable && matches!(**inner, Bool(_) | Nil) {
          *test = Bool(!matches!(**inner, Bool(true)));
        }
      }
      Binary(op @ ("and" | "or"), left, right, _) => {
        self.apply(left);
        self.apply(right);
        if self.readable && matches!(**right, Bool(_) | Nil) {
          let truth = matches!(**right, Bool(true));
          if truth == (*op == "and") {
            *test = std::mem::replace(&mut **left, Nil);
          } else if left.inert() {
            *test = Bool(truth);
          }
        }
      }
      _ => {}
    }
  }
}

// A whole group of negative tests can share a single "not".
// Stop at operands that consume a value, including comparisons and
// calls. Inverting an ordering comparison would change NaN handling.
fn group_negations(test: &mut Condition) {
  fn factor(e: &mut Expr, count: usize) {
    // The shared "not" and its parentheses cost three tokens.
    if count >= 3 {
      let grouped = crate::ir::negate(invert_guard(e.clone()));
      if crate::render::fits_expression(&grouped) {
        *e = grouped;
      }
    }
  }
  fn group(e: &mut Expr) -> usize {
    match e {
      Unary(UnaryOp::Not, _) => 1,
      Binary("and" | "or", left, right, _) => {
        let a = group(left);
        let b = group(right);
        if a != 0 && b != 0 {
          return a + b;
        }
        factor(left, a);
        factor(right, b);
        0
      }
      _ => 0,
    }
  }
  if !test.retains_write() && !test.retains_negation() {
    let n = group(&mut test.expr);
    factor(&mut test.expr, n);
  }
}

#[derive(Clone, Copy)]
pub(crate) struct ReadableChoices<'a> {
  pub function: &'a crate::bytecode::NormalizedPrototype<'a>,
  // Bindings that cannot be fresh at the start of this block.
  pub reserved: Live,
  // Captured or cell-backed writes, or the whole frame when preserving layout.
  pub observable: Live,
  pub implicit_nil: Live,
  pub reference_frames: &'a [crate::ir::ReferenceFrame],
  pub choice_frame: Option<crate::ir::ChoiceFrame>,
  pub readability: &'a crate::source::ReadabilityOptions,
}

impl ReadableChoices<'_> {
  fn stack_limit(&self) -> Option<usize> {
    self
      .choice_frame
      .map(|_| usize::from(self.function.signature.stack))
  }

  // Removing the last use of the highest slot can lower the frame
  // on every path. Only a callback above a callee's temporaries can
  // observe the size of the entire frame across different arms.
  fn observed_stack_limit(&self) -> Option<usize> {
    self
      .choice_frame
      .filter(|frame| frame.observes_temporary)
      .map(|_| usize::from(self.function.signature.stack))
  }

  // A short circuit can write the temporary above a local. After
  // the last observer that slot is free unless shrinking the entire
  // frame would affect a callback on another path.
  fn operand_limit(&self, statement: &Stmt) -> Option<usize> {
    let frame = self.choice_frame?;
    if let Stmt::Set(to, _) = statement {
      if !frame.observes_temporary
        && matches!(to.as_slice(), [Reg(_) | RetainedLocal(_)])
        && to
          .range()
          .is_some_and(|span| span.start > frame.last_observer)
      {
        return None;
      }
    }
    self.stack_limit()
  }

  fn reserve(mut self, bound: Live) -> Self {
    self.reserved |= bound;
    self
  }

  // If one result sets the whole frame's size, its slot can
  // affect a callback that ran before either return.
  fn observed_return_slots(
    &self,
    yes: &[Stmt],
    no: &[Stmt],
    prior: Option<&Stmt>,
  ) -> Option<(usize, usize)> {
    let [Stmt::Return { site: Some(a), .. }] = yes else {
      return None;
    };
    let [Stmt::Return { site: Some(b), .. }] = no else {
      return None;
    };
    if !a.after_observer(self.reference_frames) && !b.after_observer(self.reference_frames) {
      return None;
    }
    let (local, result) = (a.base.min(b.base), a.base.max(b.base));
    // A literal uses exactly one temporary. If that register is below
    // the peak, folding a test such as "x ~= nil" into "return x"
    // can neither lower the peak nor extend it with a new result.
    if local < result && result + 1 < usize::from(self.function.signature.stack) {
      let (lower, upper) = if a.base < b.base {
        (yes, no)
      } else {
        (no, yes)
      };
      let lower = returned_value(lower)?;
      let upper = returned_value(upper)?;
      if matches!(lower, Reg(r) | RetainedLocal(r) if *r == local)
        && (matches!(upper, Bool(_) | Nil | K(_))
          || results::call_reserves_result(prior, upper, result))
      {
        return None;
      }
    }
    Some((local, result))
  }

  fn allows_return(&self, value: &Expr) -> bool {
    crate::render::fits_expression(value)
      && self
        .readability
        .return_inline_max_complexity
        .is_none_or(|max| super::readability::complexity(value) <= max)
  }
}

pub(crate) fn simplify_choices(body: &mut Vec<Stmt>, settings: Option<ReadableChoices<'_>>) {
  simplify_choice_block(body, settings, BlockEnd::Ordinary);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockEnd {
  Ordinary,
  Alternative,
  BeforeLoopTest,
  WhileBody,
}

fn literal_guard_term(test: &Expr) -> bool {
  match test {
    Bool(_) | Nil => true,
    Unary(UnaryOp::Not, inner) => literal_guard_term(inner),
    Binary("and" | "or", a, b, _) => literal_guard_term(a) || literal_guard_term(b),
    _ => false,
  }
}

fn simplify_choice_block(
  body: &mut Vec<Stmt>,
  settings: Option<ReadableChoices<'_>>,
  end: BlockEnd,
) {
  if settings.is_some() && matches!(end, BlockEnd::Ordinary | BlockEnd::Alternative) {
    transfers::simplify_labels(body, &[]);
  }
  if let Some(options) = settings {
    unused::rejoin_returns(body, options);
  }
  let normalize = |test: &mut Condition| {
    if test.retains_write() {
      // Fold the branch while keeping a scalar write in its original slot.
      if let Some(options) = settings {
        if !test.retains_frame()
          && !matches!(test.expr, Nil | Bool(_))
          && matches!(test.tested_value(), K(_) | Nil | Bool(_))
        {
          if let Some(truth) = super::predicates::fixed_truth(test, &options.function.constants) {
            test.expr = Bool(truth);
          }
        }
      }
      return;
    }
    if unused::keeps_skipped_arm(test) || settings.is_some() && test.retains_negation() {
      return;
    }
    NormalizeTest {
      readable: settings.is_some(),
    }
    .apply(&mut test.expr);
    if let Some(options) = settings {
      let fold = |expr: &mut Expr| {
        super::predicates::simplify_test(
          expr,
          &options.function.constants,
          options.stack_limit(),
          !options.observable,
        )
      };
      // Folding an effectful prefix and a contradictory suffix to
      // `lookup and false` can add a write that releases the lookup.
      if test.observed_result() && !test.callback_free() && unused::outcome(test).is_none() {
        let mut folded = test.expr.clone();
        fold(&mut folded);
        if !literal_guard_term(&folded) {
          test.expr = folded;
        }
      } else {
        fold(&mut test.expr);
      }
    }
  };
  // Entry values belong to the root block. A loop, for example,
  // can reach a nested return with a value from an earlier iteration.
  let mut nested = settings.map(|options| ReadableChoices {
    implicit_nil: Live::EMPTY,
    ..options
  });
  let mut rest = body.as_mut_slice();
  while let Some((stmt, tail)) = rest.split_first_mut() {
    rest = tail;
    if let Some(opts) = nested {
      opts.initialize_nil(stmt, rest);
      iteration::simplify(stmt, opts);
    }
    if let Some(opts) = settings {
      transfers::simplify_iteration_exit(stmt);
      unused::preserve_frame(stmt, opts);
      guards::collect_alternatives(stmt);
      guards::share_nested(stmt, opts);
    }
    // Simplify the condition before using it as a fact. On either
    // path through `if x and true` we already know the truth of x.
    if let Stmt::If(test, ..) | Stmt::While(_, test, ..) = stmt {
      normalize(test);
    }
    if let Some(opts) = settings {
      guards::refine_tests(stmt, rest, opts);
    }
    match stmt {
      Stmt::If(_, yes, no) => {
        simplify_choices(yes, nested);
        simplify_choice_block(no, nested, BlockEnd::Alternative);
      }
      Stmt::ElseIf(arms, tail) => {
        for (test, arm) in &mut *arms {
          normalize(test);
          simplify_choices(arm, nested);
        }
        simplify_choice_block(tail, nested, BlockEnd::Alternative);
        if let Some(opts) = settings {
          if let Some(top) = opts.stack_limit() {
            unused::preserve_alternatives(arms, tail, top);
          } else if arms.len() >= 3 {
            // A single preceding test was handled by refine_tests.
            super::predicates::refine_alternatives(
              arms
                .iter_mut()
                .filter(|(test, _)| guards::direct(test))
                .map(|(test, _)| &mut test.expr),
              &opts.function.constants,
              !opts.observable,
            );
          }
        }
      }
      Stmt::While(setup, _, b, ..) => {
        if settings.is_some() && !setup.is_empty() {
          simplify_choice_block(setup, nested, BlockEnd::BeforeLoopTest);
        }
        let inner = nested.map(|opts| {
          opts.reserve(
            setup
              .iter()
              .fold(Live::EMPTY, |set, stmt| set | stmt.free_registers()),
          )
        });
        simplify_choice_block(b, inner, BlockEnd::WhileBody);
      }
      Stmt::Repeat(b, test, ..) => {
        normalize(test);
        simplify_choices(b, nested);
      }
      Stmt::For(i, _, b, _) => simplify_choices(b, nested.map(|opts| opts.reserve(bit(*i)))),
      Stmt::Each(i, count, _, b, _) => {
        simplify_choices(b, nested.map(|opts| opts.reserve(range(*i, *i + *count))))
      }
      Stmt::Locals(slots, b, end) => {
        let initializer = match b.as_slice() {
          [write, Stmt::Return { .. }] => write.local_initializer().unwrap_or_default(),
          _ => Live::EMPTY,
        };
        simplify_choices(b, nested);
        // A terminal block can lose its sole initializer when a return
        // consumes the value. Keep every binding used by the return.
        if let (Some(opts), [ret @ Stmt::Return { .. }]) = (nested, b.as_slice()) {
          if matches!(
            end,
            crate::ir::LocalScopeEnd::Inferred | crate::ir::LocalScopeEnd::Shared
          ) {
            *slots &= (opts.observable & !initializer) | ret.free_registers();
          }
        }
      }
      _ => {}
    }
    // A write in a nested arm may refer to an existing outer local.
    if let Some(opts) = &mut nested {
      super::predicates::simplify(
        stmt,
        &opts.function.constants,
        opts.reserved & opts.observable,
        opts.operand_limit(stmt),
        !opts.observable,
      );
      super::assignments::simplify_padding(stmt, opts.function, opts.operand_limit(stmt).is_some());
      transfers::fold_guards(stmt);
      loops::simplify(stmt, *opts);
      opts.reserved |= stmt.free_registers();
    }
  }
  // Folding these returns can replace a TEST and branch with TESTSET.
  if let Some(options) = settings {
    if end != BlockEnd::BeforeLoopTest {
      guards::share_tails(body);
    }
    unused::remove_empty_branches(body, end);
    unused::remove_call_clears(body, options);
    adjacent::join(body, options);
    guards::combine_tests(body);
    let mut selected = false;
    let mut finish_test = |test: &mut Condition| {
      if !test.observed_result() && !test.retains_write() {
        if let Some(expr) = super::predicates::joined_test(
          test,
          &options.function.constants,
          options.stack_limit(),
          !options.observable,
        ) {
          // A constant produced by joining guards can make an arm
          // disappear after the frame checks on the original tests.
          let constant = matches!(expr, Bool(_));
          if !constant || options.stack_limit().is_none() {
            selected |= constant;
            test.expr = expr;
          }
        }
      }
      group_negations(test);
    };
    for stmt in body.iter_mut() {
      match stmt {
        Stmt::If(test, ..) | Stmt::While(_, test, ..) | Stmt::Repeat(_, test, ..) => {
          finish_test(test)
        }
        Stmt::ElseIf(arms, _) => {
          for (test, _) in arms {
            finish_test(test);
          }
        }
        _ => {}
      }
      if let Some(action) = options.shared_action(stmt) {
        *stmt = action;
      }
    }
    if selected {
      unused::remove_empty_branches(body, end);
    }
    options.combine_updates(body);
    // Loop setup falls through to a test in the same Lua block. A
    // top-level return or break here would make that test illegal.
    if end == BlockEnd::BeforeLoopTest {
      return;
    }
    if !guards::trim_unreachable(body, options.observed_stack_limit()) {
      return;
    }
    FoldTerminalReturns {
      options,
      keep_chain: end == BlockEnd::Alternative && body.len() == 1,
    }
    .apply(body);
  }
}

struct FoldTerminalReturns<'a> {
  options: ReadableChoices<'a>,
  keep_chain: bool,
}

impl Transform<&mut Vec<Stmt>> for FoldTerminalReturns<'_> {
  type Output = ();

  fn apply(&self, body: &mut Vec<Stmt>) {
    // Only a terminal branch can become a return statement in Lua source.
    // Keep a long dispatcher as separate arms so the expression stays readable.
    let mut following = body.pop_if(|s| matches!(s, Stmt::Return { .. }));
    let mut preserve_last = self.keep_chain;
    for _ in 0..2 {
      self.options.forward_result(body, &mut following);
      unused::merge_equal_returns(body, &mut following);
      let Some((stmt, prefix)) = body.split_last_mut() else {
        break;
      };
      if let Some(result) = self.options.shared_return(stmt, following.as_slice()) {
        body.pop();
        following = Some(result);
        continue;
      }
      let Some(TerminalValue { value, keep_local }) =
        PlanTerminalReturn(self.options).plan((&*stmt, following.as_slice(), prefix.last()))
      else {
        break;
      };
      if !self.options.allows_return(&value) {
        // Preserve the split returns selected by the caller's budget.
        preserve_last = true;
        break;
      }
      let result = Stmt::synthetic_return(vec![value]);
      if let Stmt::ElseIf(arms, tail) = stmt {
        if arms.len() > 1 {
          arms.pop();
          *tail = vec![result];
          // Earlier arms can still fall through to the following statement.
          continue;
        }
      }
      body.pop();
      following = Some(result);
      if keep_local {
        break;
      }
    }
    let incoming = Live::below(self.options.function.incoming_registers());
    guards::lift_exits(body, &mut following, preserve_last, incoming);
    body.extend(following);
  }
}

struct TerminalValue {
  value: Expr,
  keep_local: bool,
}

struct PlanTerminalReturn<'a>(ReadableChoices<'a>);

impl Plan<(&Stmt, &[Stmt], Option<&Stmt>)> for PlanTerminalReturn<'_> {
  type Output = Option<TerminalValue>;

  fn plan(&self, (statement, following, prior): (&Stmt, &[Stmt], Option<&Stmt>)) -> Self::Output {
    let (test, yes, no) = match statement {
      Stmt::If(test, yes, no) => (test, yes, no),
      Stmt::ElseIf(arms, no) => {
        let (test, yes) = arms.last()?;
        (test, yes, no)
      }
      _ => return None,
    };
    let no = if no.is_empty() { following } else { no };
    if test.explicit_skip().is_some()
      || unused::keeps_skipped_arm(test)
      || test.retains_negation() && test.retains_write()
    {
      return None;
    }
    let observed = self.0.observed_return_slots(yes, no, prior);
    let yes = returned_value(yes)?;
    let no = returned_value(no)?;
    let site = if matches!(statement, Stmt::If(..)) {
      ChoiceSite::Return
    } else {
      ChoiceSite::ElseIf
    };
    let kept = retained_value(test, yes, no, OptimizationLevel::Readable);
    if let Some((local, result)) = observed {
      // A short-circuit expression can still evaluate its fallback
      // above the local. Keep that local in place on the next pass.
      let same_fallback = result == local + 1
        && matches!(&kept, Some(Binary("and" | "or", left, ..))
          if matches!(left.as_ref(), Reg(r) | RetainedLocal(r) if *r == local));
      if local != result && !same_fallback {
        return None;
      }
    }
    let value =
      kept.or_else(|| readable_choice(test, yes, no, &self.0.function.constants, site))?;
    Some(TerminalValue {
      value,
      keep_local: observed.is_some(),
    })
  }
}
