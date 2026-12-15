//! Select the operand setup that can be folded into a captured declaration.

use super::super::operand_captures;
use crate::ir::{Expr, Stmt, UnaryOp};
use crate::pass::Plan;
use crate::registers::Registers;
use std::ops::Range;
use Expr::*;

pub(super) struct PlanDeclarationSetup {
  pub frame: Range<usize>,
  pub open: Registers,
  pub try_capture_scopes: bool,
}

impl Plan<&[Stmt]> for PlanDeclarationSetup {
  type Output = Option<(usize, Vec<Stmt>)>;

  fn plan(&self, prefix: &[Stmt]) -> Self::Output {
    let mut setup = Vec::new();
    let base = self.frame.start;
    for stmt in prefix.iter().rev() {
      // A field store through the same slot just before a fresh
      // initializer belongs to the preceding statement.
      if matches!(stmt, Stmt::Set(to, _) if matches!(to.as_slice(),
        [Field(table, _)] if table.as_ref() == &Reg(base)))
        && setup
          .last()
          .and_then(Stmt::local_initializer)
          .is_some_and(|slots| slots.contains(base))
      {
        break;
      }
      let Some(copy) = self.copy_setup(stmt) else {
        break;
      };
      setup.push(copy);
    }
    if setup.is_empty() {
      return None;
    }
    setup.reverse();
    Some((prefix.len() - setup.len(), setup))
  }
}

impl PlanDeclarationSetup {
  fn copy_setup(&self, stmt: &Stmt) -> Option<Stmt> {
    let Stmt::If(test, fallback, otherwise) = stmt else {
      return self.copy_assignment(stmt);
    };
    let condition = match &test.expr {
      Unary(UnaryOp::Not, condition) => condition.as_ref(),
      expr => expr,
    };
    let Reg(register) = condition else {
      return None;
    };
    if !otherwise.is_empty()
      || !self.frame.contains(register)
      || !matches!(fallback.last(), Some(Stmt::Set(to, _)) if to.as_slice() == [Reg(*register)])
    {
      return None;
    }
    // Simplification can recover an in-place `and` or `or` initializer here.
    // The declaration plan still checks the folded writes before committing.
    let setup = fallback
      .iter()
      .map(|stmt| self.copy_assignment(stmt))
      .collect::<Option<Vec<_>>>()?;
    Some(Stmt::If(test.clone(), setup, Vec::new()))
  }

  fn copy_assignment(&self, stmt: &Stmt) -> Option<Stmt> {
    let Stmt::Set(targets, values) = stmt else {
      return None;
    };
    let base = self.frame.start;
    if !targets.iter().all(|target| match target {
      Reg(register) => *register >= base,
      Field(receiver, _) => {
        matches!(receiver.as_ref(), Reg(r) | RetainedLocal(r)
          if *r >= base && !self.open.contains(*r))
      }
      _ => false,
    }) {
      return None;
    }
    let captured = operand_captures(values);
    if captured != Registers::EMPTY {
      let closure_setup = matches!(values.as_slice(), [Closure { .. }])
        || matches!(values.as_slice(), [Call(.., slot) | Method(.., slot)]
          if self.try_capture_scopes || matches!(targets.as_slice(), [Reg(dst)] if dst == slot));
      if !closure_setup || captured & !(self.open | Registers::below(base)) != Registers::EMPTY {
        return None;
      }
    }
    Some(Stmt::Set(targets.clone(), values.clone()))
  }
}
