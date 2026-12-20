//! Merge tests that contribute a boolean to a short-circuit result.
use super::super::guards::join_predicates;
use super::{binary, invert_guard, ValueGroup};
use crate::ir::{boolean, Expr, UnaryOp};
use crate::pass::Plan;
use crate::registers::Registers;
use crate::structure::{short_circuit::GuardReducer, ValueRegion, ValueTerm, ValueTest};

// A TEST that jumps to LOADFALSE on a falsy input returns false even
// for nil. A jump to LOADTRUE on a truthy input works symmetrically.
fn converted(term: &ValueTerm) -> bool {
  matches!(term.test, ValueTest::Register { jump_on_truthy, .. }
    if term.literal_on_jump == Some(jump_on_truthy))
}

pub(super) fn assemble(
  region: &ValueRegion,
  mut operands: Vec<ValueGroup>,
  mut fallback: ValueGroup,
) -> Option<ValueGroup> {
  let mut terms = region.terms.as_slice();
  let join = region.continuation;
  let Some(mut start) = terms.iter().rposition(converted) else {
    let regrouped = (PlanGuardedFallback { region }).plan((&operands, &fallback));
    return ValueGroup::assemble(operands, terms, fallback, join).or(regrouped);
  };

  // Independent conversions such as `not not (a or b) or not not (c and d)`
  // can share the same pair of literal loads. Group the final pair first.
  if start + 1 == terms.len() {
    let (last, prior) = terms.split_last()?;
    if last.true_operand.is_some()
      || last.rejoins()
      || prior.iter().any(|t| t.taken == last.skipped)
    {
      return None;
    }
    let operand = operands.pop()?;
    let Expr::Unary(UnaryOp::Not | UnaryOp::MaterializedNot, outer) = fallback.value else {
      return None;
    };
    let Expr::Unary(UnaryOp::Not | UnaryOp::MaterializedNot, inner) = *outer else {
      return None;
    };
    let op = if last.literal_on_jump? { "or" } else { "and" };
    fallback.instructions.start = operand.instructions.start;
    fallback.live_hidden_writes |= operand.live_hidden_writes;
    fallback.value = boolean(binary(op, operand.value, *inner));
    // A skipped operand can supply its own setup and its only
    // conversion here. No earlier boolean remains to group.
    if prior.is_empty() && !last.setup.is_empty() {
      return ValueGroup::assemble(Vec::new(), &[], fallback, join);
    }
    start = prior.iter().rposition(converted)?;
    terms = prior;
  }

  // In `not not (a and b) and c` the first TEST jumps directly to a
  // false literal. Only the prefix is boolean. The suffix can return nil.
  let (end, tested) = prefix(terms, &operands, start)?;
  let from = terms[0].setup.start;
  // Two NOT instructions at the very end can convert the whole chain.
  // Keep the conversion outside so literal inputs keep their polarity.
  if end + 1 == terms.len() {
    if let Some(value) = converted_operand(&mut fallback.value) {
      let op = if terms[end].literal_on_jump? {
        "or"
      } else {
        "and"
      };
      *value = binary(
        op,
        invert_guard(tested),
        std::mem::replace(value, Expr::Nil),
      );
      fallback.instructions.start = from;
      return ValueGroup::assemble(Vec::new(), &[], fallback, join);
    }
  }
  operands[end].value = Expr::Unary(UnaryOp::Not, Box::new(tested));
  operands[end].instructions.start = from;
  operands.drain(..end);
  ValueGroup::assemble(operands, &terms[end..], fallback, join)
}

fn converted_operand(value: &mut Expr) -> Option<&mut Expr> {
  let Expr::Unary(UnaryOp::MaterializedNot, inner) = value else {
    return None;
  };
  let Expr::Unary(UnaryOp::MaterializedNot, operand) = &mut **inner else {
    return None;
  };
  Some(operand)
}

// Stop at the first test where every edge either selects the same
// literal or reaches the next operand. A live write prevents folding.
fn prefix(terms: &[ValueTerm], operands: &[ValueGroup], start: usize) -> Option<(usize, Expr)> {
  let end = (start + 1..terms.len()).find(|&index| {
    let last = &terms[index];
    last.literal_on_jump.is_some()
      && terms[..index]
        .iter()
        .all(|term| term.taken == last.taken || term.taken <= last.skipped)
  })?;
  let last = &terms[end];
  let mut guard = GuardReducer::new();
  for (term, operand) in terms[..=end].iter().zip(operands) {
    if term.true_operand.is_some()
      || term.rejoins()
      || term.test.copied_slot().is_some()
      || operand.live_hidden_writes != Registers::EMPTY
    {
      return None;
    }
    let condition = if operand.yes == term.skipped {
      operand.value.clone()
    } else {
      invert_guard(operand.value.clone())
    };
    guard.push(term.skipped, term.taken, condition, join_predicates);
  }
  let (jump, condition) = guard.reduced()?;
  if jump != last.taken {
    return None;
  }
  let tested = if last.literal_on_jump? {
    condition.clone()
  } else {
    invert_guard(condition.clone())
  };
  Some((end, tested))
}

struct PlanGuardedFallback<'a> {
  region: &'a ValueRegion,
}

impl Plan<(&[ValueGroup], &ValueGroup)> for PlanGuardedFallback<'_> {
  type Output = Option<ValueGroup>;

  fn plan(&self, (operands, fallback): (&[ValueGroup], &ValueGroup)) -> Self::Output {
    let region = self.region;
    let join = region.continuation;
    if !region.has_boolean_tail
      || region
        .terms
        .iter()
        .any(|term| term.true_operand.is_some() || term.rejoins())
      || operands.len() < 2
      || fallback.live_hidden_writes != Registers::EMPTY
    {
      return None;
    }

    let mut guard = GuardReducer::new();
    for (term, operand) in region.terms.iter().zip(operands) {
      // A false test can deliver its own value to the join. This edge
      // cannot become the left side of an OR reduction because it exits
      // the prefix instead of entering another operand. Nil stays nil.
      let selects_tested_value = term.taken == join
        && matches!(
          term.test,
          ValueTest::Register {
            source,
            on_jump_copy,
            jump_on_truthy: false,
          } if on_jump_copy.map_or(source, |copy| copy.destination) == region.result
        );
      if term.literal_on_jump == Some(true)
        || term.taken == join && !selects_tested_value
        || matches!(
          term.test,
          ValueTest::Register {
            on_jump_copy: Some(_),
            ..
          }
        ) && !selects_tested_value
        || operand.live_hidden_writes != Registers::EMPTY
      {
        return None;
      }
      let (jump, condition) = if operand.yes == term.skipped {
        (operand.no, operand.value.clone())
      } else {
        (operand.yes, invert_guard(operand.value.clone()))
      };
      guard.push(term.skipped, jump, condition, join_predicates);
    }
    let (jump, condition) = guard.reduced()?;
    (jump == join).then(|| ValueGroup {
      instructions: operands[0].instructions.start..join,
      yes: join,
      no: join,
      value: binary("and", condition.clone(), fallback.value.clone()),
      live_hidden_writes: Registers::EMPTY,
    })
  }
}
