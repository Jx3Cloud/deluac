//! Split a condition only when its exits supply different values.
//! A comparison can select a literal while a neighboring operand
//! supplies its own truthy value, false or nil directly to RETURN.
use super::{BranchStep, LiteralReturn, RegionBounds};
use crate::bytecode::Op;
use crate::ir::{negate, Expr, Lift, Stmt};
use crate::registers::Registers;
use crate::structure::short_circuit::{GuardExpr, ShortCircuit};

impl LiteralReturn {
  pub(super) fn mixed_returns(
    &self,
    lift: &mut Lift<'_>,
    bounds: &RegionBounds,
    body: &mut Vec<Stmt>,
    peak: Option<usize>,
  ) -> Option<BranchStep> {
    let mut seq = Vec::new();
    let mut exits = GuardExits {
      plan: self,
      prefix: body,
      kept: body.len(),
      depth: bounds.depth,
      peak,
    };
    let falls_through = exits.lower(lift, &self.guard, &mut seq)?;
    let kept = exits.kept;
    let yes = self.then_arm(lift, bounds)?;
    if falls_through {
      seq.extend(yes);
    }
    body.truncate(kept);
    Some(BranchStep::plain(
      self.tail.return_pc + 1,
      Stmt::locals(Registers::EMPTY, seq),
    ))
  }
}

struct GuardExits<'a> {
  plan: &'a LiteralReturn,
  prefix: &'a [Stmt],
  kept: usize,
  peak: Option<usize>,
  depth: usize,
}

impl GuardExits<'_> {
  fn prepare(&mut self, lift: &Lift<'_>, pc: usize, value: Expr) -> Option<Expr> {
    if !value.reads().contains(self.plan.tail.result) {
      return Some(value);
    }
    if pc != self.plan.guard.first_test() {
      return None;
    }
    let (value, _, kept) = self.plan.inline_prefix(lift, pc, self.prefix, value)?;
    self.kept = kept;
    Some(value)
  }

  // Only the fallthrough path reaches the original then arm. A bare
  // jump has no fallthrough. An OR can bypass its entire right side.
  fn lower(&mut self, lift: &mut Lift<'_>, guard: &GuardExpr, seq: &mut Vec<Stmt>) -> Option<bool> {
    match guard {
      GuardExpr::Join(ShortCircuit::And, left, right) => {
        if !self.lower(lift, left, seq)? {
          return Some(false);
        }
        self.lower(lift, right, seq)
      }
      GuardExpr::Join(ShortCircuit::Or, left, right) => {
        let pc = left.first_test();
        let operand = self.plan.predicate(lift, left, self.depth)?;
        let value = self.prepare(lift, pc, operand)?;
        let mut on_false = Vec::new();
        self.lower(lift, right, &mut on_false)?;
        seq.push(Stmt::If(lift.condition(pc, value), on_false, Vec::new()));
        Some(true)
      }
      GuardExpr::Test { start, test } => {
        let (start, test) = (*start, *test);
        let tail = self.plan.tail;
        if lift.ins(test)?.0 == Op::Jmp {
          seq.push(tail.return_value(test, self.peak, Expr::Bool(tail.truth)));
          return Some(false);
        }
        let copy = lift.plain_jump_target(test + 1)? == tail.return_pc;
        let truthy = copy && LiteralReturn::jump_on_truth(lift, test);
        let expr = self.plan.test_operand(lift, start, test, self.depth)?;
        let value = self.prepare(lift, test, if truthy { negate(expr) } else { expr })?;
        let guard =
          if copy && !matches!(value, Expr::Reg(r) | Expr::RetainedLocal(r) if r < tail.result) {
            tail.test_once(lift, test, start..test + 1, value, truthy, None)
          } else {
            let selected = if copy {
              value.clone()
            } else {
              Expr::Bool(tail.truth)
            };
            let ret = tail.return_value(test, self.peak, selected);
            Stmt::If(
              lift.condition(test, if truthy { value } else { negate(value) }),
              vec![ret],
              vec![],
            )
          };
        seq.push(guard);
        Some(true)
      }
    }
  }
}
