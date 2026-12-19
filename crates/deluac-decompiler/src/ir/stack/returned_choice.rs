//! Keep the local that receives a comparison or short-circuit choice before return.

use super::StatementOrigins;
use crate::bytecode::{Exit, Operation, RegisterValue, Test};
use crate::ir::{Expr, Lift, Stmt};
use crate::pass::Analyze;
use crate::registers::Registers;

pub(super) struct ReturnedChoiceInput<'state, 'code> {
  pub lift: &'state Lift<'code>,
  pub return_pc: usize,
  pub register: usize,
  pub body: &'state [Stmt],
  pub origins: &'state StatementOrigins,
}

pub(super) struct AnalyzeReturnedChoice;

// A comparison writes its result with a pair of boolean loads. If
// evaluation uses a higher slot without touching the result register,
// that lower slot was occupied before the comparison.
fn assigned_comparison(lift: &Lift<'_>, start: usize, end: usize, register: usize) -> bool {
  let Some(test) = end.checked_sub(4).filter(|&pc| start <= pc) else {
    return false;
  };
  let Some(step) = lift.graph.at(test) else {
    return false;
  };
  matches!(step.operation, Operation::Test(Test::Compare { .. }))
    && !step.flow.reads.contains(register)
    && step.flow.reads & !Registers::below(register + 1) != Registers::EMPTY
    && [false, true].into_iter().enumerate().all(|(offset, bit)| {
      matches!(lift.graph.at(test + 2 + offset).map(|step| step.operation),
        Some(Operation::Load { destination, value: RegisterValue::Boolean(value) })
        if destination == register && value == bit)
    })
    && lift
      .graph
      .possible_writes(start..test)
      .is_some_and(|writes| !writes.contains(register))
}

impl Analyze<ReturnedChoiceInput<'_, '_>> for AnalyzeReturnedChoice {
  type Facts = bool;

  fn analyze(&self, input: ReturnedChoiceInput<'_, '_>) -> bool {
    let ReturnedChoiceInput {
      lift,
      return_pc,
      register,
      body,
      origins,
    } = input;
    let Some((Stmt::Set(targets, values), prefix)) = body.split_last() else {
      return false;
    };
    let ([Expr::Reg(dst)], [value @ Expr::Binary(op, ..)]) =
      (targets.as_slice(), values.as_slice())
    else {
      return false;
    };
    if *dst != register {
      return false;
    }
    let Some(origin) = origins.operand_at(prefix.len()) else {
      return false;
    };
    if !matches!(*op, "and" | "or") {
      return value.is_boolean()
        && assigned_comparison(lift, origin.instruction, return_pc, register);
    }
    // TESTSET can copy a short-circuit operand directly into the
    // returned local. A copy down from a higher register identifies
    // the assignment even if the declaration belongs to an outer arm.
    lift
      .graph
      .lift_block(origin.instruction..return_pc)
      .filter_map(Result::ok)
      .any(|instruction| {
        matches!(instruction.operation, Operation::TestSet(test)
          if test.copy.destination == register && test.copy.source > register)
          && instruction
            .exit
            .branch()
            .and_then(|(jump, _)| lift.graph.lift(jump).ok())
            .is_some_and(|jump| jump.exit == Exit::Jump(return_pc))
      })
  }
}
