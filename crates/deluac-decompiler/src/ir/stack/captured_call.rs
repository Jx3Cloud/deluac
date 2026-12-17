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
      results: Arity::Fixed(results),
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
    // The result window overwrites the previous operands in those slots.
    let open = lift.captured_at(instruction.pc);
    let (start, call) = PlanCapturedCallOperands.plan(CapturedCallOperands {
      setup: input.body,
      call: input.call,
      open,
      live_after: lift.live_on_entry(continuation, open) & !range(callee, callee + results),
      cells: Registers::EMPTY,
      constants: lift.f.constant_pool(),
      optimization: lift.optimization,
      require_argument_capture: false,
    })?;
    let origin = input.origins.operand_at(start)?;
    // A multi-result call can occupy the same registers as its
    // arguments. If an argument opens a capture, preserve that boundary
    // for the later declaration pass that sees the whole result group.
    if lift.has_external_entry(origin.instruction, continuation)
      || results > 1
        && lift.graph.captures_in(origin.instruction..instruction.pc) != Registers::EMPTY
    {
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
