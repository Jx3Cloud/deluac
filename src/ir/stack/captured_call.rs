//! Keep call operands together when a closure in another scope reuses their slots.

use super::CallFrameInput;
use crate::bytecode::{Arity, Operation, Values};
use crate::ir::{origins::OperandGroup, Expr};
use crate::pass::Plan;
use crate::registers::{range, Registers};
use crate::simplify::{CapturedCallOperands, PlanCapturedCallOperands};
use crate::source::OptimizationLevel;

pub(super) struct PlanCapturedCallFrame;

impl Plan<&CallFrameInput<'_, '_>> for PlanCapturedCallFrame {
  type Output = Option<(Expr, OperandGroup)>;

  fn plan(&self, input: &CallFrameInput<'_, '_>) -> Self::Output {
    let lift = &*input.lift;
    let instruction = input.instruction;
    let Operation::Call {
      callee,
      arguments: Values {
        count: Arity::Fixed(arguments),
        ..
      },
      results: Arity::Fixed(results @ 0..=1),
    } = instruction.operation
    else {
      return None;
    };
    let frame = range(callee, callee + arguments + 1);
    if lift.optimization != OptimizationLevel::Roundtrip
      || lift.all_captures & frame == Registers::EMPTY
    {
      return None;
    }
    let continuation = instruction.end;
    // A closure in another region can capture a slot that this call
    // uses as scratch. Use the captures and liveness at this site.
    // A live call result replaces the previous operand in the base slot.
    let (start, call) = PlanCapturedCallOperands.plan(CapturedCallOperands {
      setup: input.body,
      call: input.call,
      open: lift.captured_at(instruction.pc),
      live_after: lift.live_at(continuation) & !range(callee, callee + results),
      cells: Registers::EMPTY,
      constants: lift.f.constant_pool(),
      optimization: lift.optimization,
      require_argument_capture: false,
    })?;
    let origin = input.origins.operand_at(start)?;
    if lift.has_external_entry(origin.instruction, continuation) {
      return None;
    }
    Some((
      call,
      OperandGroup {
        origin,
        continuation,
      },
    ))
  }
}
