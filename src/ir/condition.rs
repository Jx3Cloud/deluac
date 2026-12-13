//! Keep the test that consumed a value attached to its branch as operands fold.
use super::{binary, Expr, Lift, UnaryOp};
use crate::registers::{slot, Registers};
use std::ops::Range;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub(crate) struct Condition {
  pub expr: Expr,
  origin: Option<TestOrigin>,
}

#[derive(Clone, Debug)]
struct TestOrigin {
  // The single-entry prefix in this prototype's normalized instruction
  // graph. Its exclusive end is the test, even for an empty prefix.
  setup: Range<usize>,
  // Test inputs defined in its own basic block and dead on both successors.
  prepared: Registers,
  // Later terms are lifted together with their setup. Their first written
  // slots are known even if the leading comparison uses only local operands.
  following: Vec<InlinedTest>,
}

#[derive(Clone, Debug)]
pub(super) struct InlinedTest {
  pub setup: Range<usize>,
  pub base: Option<usize>,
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
    Self { expr, origin: None }
  }

  pub fn prepared_inputs(&self) -> Registers {
    self
      .origin
      .as_ref()
      .map_or(Registers::EMPTY, |site| site.prepared)
  }

  pub fn setup(&self) -> Option<&Range<usize>> {
    Some(&self.origin.as_ref()?.setup)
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

  // Use for rewrites that preserve the order of the original tests.
  pub fn map_expr(mut self, transform: impl FnOnce(Expr) -> Expr) -> Self {
    self.expr = transform(self.expr);
    self
  }

  pub fn and(mut self, right: Self) -> Self {
    let base = right.first_temporary(right.reads());
    if let (Some(first), Some(next)) = (&mut self.origin, right.origin) {
      first.following.push(InlinedTest {
        setup: next.setup,
        base,
      });
      first.following.extend(next.following);
    } else {
      // A synthetic operand has no test to pair with this expression.
      self.origin = None;
    }
    self.expr = binary("and", self.expr, right.expr);
    self
  }

  // A producer may have initialized a named local. Only after substitution
  // can we tell whether the expression still reads that binding.
  fn first_temporary(&self, reads: Registers) -> Option<usize> {
    let mut first = &self.expr;
    while let Expr::Binary("and" | "or", left, ..) | Expr::Unary(UnaryOp::Not, left) = first {
      first = left;
    }
    let direct = |value: &Expr| {
      matches!(
        value,
        Expr::Reg(_) | Expr::RetainedLocal(_) | Expr::K(_) | Expr::Nil | Expr::Bool(_)
      )
    };
    match first {
      Expr::Binary("==" | "~=" | "<" | "<=" | ">" | ">=", a, b, _) if direct(a) && direct(b) => {
        None
      }
      simple if direct(simple) => None,
      _ => (self.prepared_inputs() & !reads).iter().next(),
    }
  }

  pub fn temporary_base(&self) -> Option<usize> {
    let origin = self.origin.as_ref()?;
    let reads = self.reads();
    let mut base = self.first_temporary(reads);
    // Every term of one condition starts above the same active locals.
    for next in origin.following.iter().filter_map(|term| term.base) {
      if base.is_some_and(|r| r != next) {
        return None;
      }
      base = Some(next);
    }
    let base = base?;
    (reads & !Registers::below(base) == Registers::EMPTY).then_some(base)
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
    let prepared = self.prepared_test_inputs(setup.clone());
    Condition {
      expr,
      origin: Some(TestOrigin {
        setup,
        prepared,
        following,
      }),
    }
  }

  fn prepared_test_inputs(&self, setup: Range<usize>) -> Registers {
    let pc = setup.end;
    let Some(test) = self.graph.at(pc) else {
      return Registers::EMPTY;
    };
    let mut inputs = test.flow.reads;
    let mut pending = inputs;
    let mut prepared = Registers::EMPTY;
    // Follow only the contiguous definitions feeding the test. A second
    // comparison operand can itself have a chain of input loads.
    for producer in setup.rev().map_while(|at| self.graph.at(at)) {
      let Some(dst) = producer.value_destination() else {
        break;
      };
      if !inputs.contains(dst) {
        break;
      }
      let written = slot(dst);
      if pending.contains(dst) {
        pending &= !written;
        if self.dead_on_edges(pc, written) {
          prepared |= written;
        }
      }
      if pending == Registers::EMPTY {
        break;
      }
      inputs = (inputs & !written) | producer.flow.reads;
    }
    prepared
  }
}
