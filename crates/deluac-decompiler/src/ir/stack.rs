//! Lift calls and returns with explicit ownership of open result windows.
mod captured_call;
mod open_call;
mod returned_choice;

use super::lowering::RegionBounds;
use super::origins::{OperandGroup, StatementOrigins};
use super::prototype::entry_local_slots;
use super::{regs, Capture, Expr, Lift, Stmt};
use crate::bytecode::{Arity, BlockInstruction, Exit, Operation, RegisterValue, Values};
use crate::pass::{Analyze, Plan, Transform};
use crate::registers::{range, Registers};
use crate::source::OptimizationLevel;
use returned_choice::{AnalyzeReturnedChoice, ReturnedChoiceInput};
use Expr::Reg;

#[derive(Default)]
pub(super) struct OpenValues {
  pending: Option<OpenResult>,
}

struct OpenResult {
  producer: usize,
  first: usize,
  expression: Expr,
}

impl OpenValues {
  pub fn is_pending(&self) -> bool {
    self.pending.is_some()
  }

  pub fn accepts(&self, operation: Operation<'_>) -> bool {
    !self.is_pending() || operation.open_input().is_some()
  }

  fn defer(&mut self, producer: usize, first: usize, expression: Expr) {
    self.pending = Some(OpenResult {
      producer,
      first,
      expression,
    });
  }

  pub fn take(&mut self, values: Values) -> Option<Vec<Expr>> {
    match values.count {
      Arity::Fixed(count) => Some(regs(values.first, count)),
      Arity::Open => {
        let result = self.pending.as_ref()?;
        let fixed = result.first.checked_sub(values.first)?;
        let mut operands = regs(values.first, fixed);
        let result = self.pending.take()?;
        operands.push(Expr::Spread(Box::new(result.expression)));
        Some(operands)
      }
    }
  }
}

pub(super) struct StackStep {
  pub continuation: usize,
  pub consumed_prefix: Option<OperandGroup>,
  pub output: StackOutput,
}

pub(super) enum StackOutput {
  Statement(Stmt),
  OpenResult,
  Empty,
}

pub(super) struct StackInput<'state, 'code> {
  pub lift: &'state mut Lift<'code>,
  pub instruction: BlockInstruction<'code>,
  pub bounds: &'state RegionBounds,
  pub operands: &'state mut OpenValues,
  pub body: &'state [Stmt],
  pub origins: &'state StatementOrigins,
}

pub(super) struct LiftStackOperation;

impl Transform<StackInput<'_, '_>> for LiftStackOperation {
  type Output = Option<StackStep>;

  fn apply(&self, input: StackInput<'_, '_>) -> Self::Output {
    let StackInput {
      lift,
      instruction,
      bounds,
      operands,
      body,
      origins,
    } = input;
    match instruction.operation {
      Operation::Call { .. } | Operation::TailCall { .. } => {
        lift.lift_call(instruction, bounds, operands, body, origins)
      }
      Operation::Return(returned) => Some(StackStep {
        continuation: instruction.end,
        consumed_prefix: None,
        output: StackOutput::Statement(lift.lift_return(
          instruction.pc,
          returned,
          operands,
          body,
          origins,
        )?),
      }),
      Operation::Vararg(results) => {
        let output = match results.count {
          Arity::Open => {
            operands.defer(instruction.pc, results.first, Expr::Varargs);
            StackOutput::OpenResult
          }
          Arity::Fixed(0) => StackOutput::Empty,
          Arity::Fixed(count) => StackOutput::Statement(Stmt::assign(
            regs(results.first, count),
            vec![Expr::Varargs],
          )),
        };
        Some(StackStep {
          continuation: instruction.end,
          consumed_prefix: None,
          output,
        })
      }
      _ => None,
    }
  }
}

impl<'code> Lift<'code> {
  fn lift_call(
    &mut self,
    instruction: BlockInstruction<'code>,
    bounds: &RegionBounds,
    operands: &mut OpenValues,
    body: &[Stmt],
    origins: &StatementOrigins,
  ) -> Option<StackStep> {
    let (callee, arguments, results) = match instruction.operation {
      Operation::Call {
        callee,
        arguments,
        results,
      } => (callee, arguments, Some(results)),
      Operation::TailCall { callee, arguments } => (callee, arguments, None),
      _ => return None,
    };
    let call = Expr::Call(Box::new(Reg(callee)), operands.take(arguments)?, callee);
    let (call, consumed_prefix) = match PlanCallFrame.plan(CallFrameInput {
      lift: self,
      instruction,
      call: &call,
      depth: bounds.depth,
      body,
      origins,
    }) {
      Some((folded, prefix)) => (folded, Some(prefix)),
      None => (call, None),
    };
    let mut continuation = instruction.end;
    let output = match results {
      None => {
        let Exit::TailCall { resume } = instruction.exit else {
          return None;
        };
        if resume < bounds.end
          && matches!(
            self.graph.lift(resume).ok().map(|i| i.operation),
            Some(Operation::Return(Values {
              count: Arity::Open,
              ..
            }))
          )
        {
          continuation = resume + 1;
        }
        StackOutput::Statement(Stmt::Return {
          site: Some(super::ReturnSite::at(callee, instruction.pc)),
          values: vec![Expr::Spread(Box::new(call))],
        })
      }
      Some(Arity::Open) => {
        operands.defer(instruction.pc, callee, call);
        StackOutput::OpenResult
      }
      Some(Arity::Fixed(0)) => StackOutput::Statement(Stmt::Call {
        base: callee,
        expression: call,
      }),
      Some(Arity::Fixed(count)) => {
        StackOutput::Statement(Stmt::assign(regs(callee, count), vec![call]))
      }
    };
    Some(StackStep {
      continuation,
      consumed_prefix,
      output,
    })
  }

  fn lift_return(
    &self,
    pc: usize,
    returned: Values,
    operands: &mut OpenValues,
    body: &[Stmt],
    origins: &StatementOrigins,
  ) -> Option<Stmt> {
    let base = returned.first;
    let single = returned.count == Arity::Fixed(1);
    // Inlining a return can release the slot of an assigned local.
    let updated_local = self.optimization == OptimizationLevel::Roundtrip
      && single
      && (pc.checked_sub(1).is_some_and(|prev| {
        // A single result can return a lower local directly. Copying it
        // up first identifies a distinct binding unless a jump skips the copy.
        self.write_inputs_above(prev, base) != Registers::EMPTY
          || self.graph.lift(prev).is_ok_and(|copy| {
            matches!(copy.operation, Operation::Load {
              destination, value: RegisterValue::Copy(source)
            } if destination == base && source < base)
              && !self.has_external_entry(prev, pc + 1)
          })
      }) || assigned_closure(body, base)
        || returned_update(body, base));
    let stored_choice = self.optimization == OptimizationLevel::Roundtrip
      && single
      && AnalyzeReturnedChoice.analyze(ReturnedChoiceInput {
        lift: self,
        return_pc: pc,
        register: base,
        body,
        origins,
      });
    let entry_local = single
      && entry_local_slots(self.f, self.optimization).contains(base)
      && match body.last() {
        Some(Stmt::Set(to, from)) => {
          matches!((to.as_slice(), from.as_slice()),
            ([Reg(dst)], [Reg(src)]) if *dst == base && *src > base)
            || matches!(to.as_slice(), [Expr::Field(table, _)]
              if matches!(table.as_ref(), Reg(receiver) if *receiver == base))
        }
        _ => false,
      };
    // The final, implicit return in 5.4+ retains the first free register.
    // An immediately preceding single return below it reads a local. At
    // that register the result is an expression, even for CONCAT or a table.
    let final_frame = self.f.final_local_count().filter(|_| {
      single && self.optimization == OptimizationLevel::Roundtrip && pc + 2 == self.f.code.len()
    });
    let mut site = super::ReturnSite::at(base, pc);
    // An open operand is deferred directly into RETURN. There is
    // no preceding assignment to carry its instruction range.
    if returned.count == Arity::Open {
      site.instructions.start = operands.pending.as_ref()?.producer;
    }
    // Lua 5.4 and 5.5 pass nvarstack to both explicit and implicit
    // bare returns. This is lexical evidence local to that exit.
    if self.f.compiler.final_local_count
      && returned.count == Arity::Fixed(0)
      && self.optimization == OptimizationLevel::Roundtrip
    {
      site.reserved = crate::registers::Registers::below(base) & !self.attempt.hidden_slots;
    } else if let Some(level) = final_frame {
      // A preceding explicit return can make the implicit one unreachable.
      // Its result still lives inside the outer block, even when the
      // returned register is below the last declared local.
      site.reserved = crate::registers::Registers::below(level) & !self.attempt.hidden_slots;
    }
    Some(Stmt::Return {
      site: Some(site),
      values: if final_frame.map_or(updated_local || stored_choice || entry_local, |first| {
        // A nested block can have additional locals. Copying a result
        // down to the returned slot proves it was already allocated.
        // A jump to the implicit return can bypass the whole arm.
        // In that case its outer frame cannot disprove a local update
        // inside the arm.
        base < first || (updated_local || stored_choice || entry_local) && self.has_external_entry(pc,pc+2) || matches!(body.last(), Some(Stmt::Set(to, from)) if
          matches!((to.as_slice(), from.as_slice()), ([Reg(dst)], [Reg(src)]) if *dst == base && src > dst))
      }) {
        vec![Expr::RetainedLocal(base)]
      } else {
        operands.take(returned)?
      },
    })
  }
}

// A self-update of a retained local already wrote the return slot.
// Folding it into the return would allocate the arithmetic result above it.
fn returned_update(body: &[Stmt], base: usize) -> bool {
  let Some(Stmt::Set(to, from)) = body.last() else {
    return false;
  };
  matches!((to.as_slice(), from.as_slice()),
    ([Reg(dst)], [value])
      if *dst == base && value.arithmetic_operands().is_some_and(|(left, right)|
        [left, right].into_iter().any(|value| matches!(value, Expr::RetainedLocal(r) if *r == base))))
}

// Keep `return f` after a forward declaration. Returning the closure
// literal directly would allocate it above the slot reserved for f.
fn assigned_closure(body: &[Stmt], base: usize) -> bool {
  let Some((Stmt::Set(to, from), prefix)) = body.split_last() else {
    return false;
  };
  let ([Reg(dst)], [Expr::Closure { captures, .. }]) = (to.as_slice(), from.as_slice()) else {
    return false;
  };
  if *dst != base {
    return false;
  }
  if captures
    .iter()
    .any(|&c| matches!(c, Capture::Local(r) if r > base))
  {
    return true;
  }
  // A single LOADNIL can reserve several forward declarations. The
  // preceding closures can fill the lower slots before this last one.
  let declaration = prefix
    .iter()
    .rev()
    .find(|stmt| !stmt.closure_initializer().is_some_and(|r| r < base));
  matches!(declaration, Some(Stmt::Set(slots, initial))
    if slots.last() == Some(&Reg(base))
      && (slots.len() > 1 && matches!(initial.as_slice(), [Expr::Nil])
        || matches!(initial.as_slice(), [Expr::RetainedInitializer(v)] if matches!(v.as_ref(), Expr::Nil))))
}

struct PlanCallFrame;

struct CallFrameInput<'state, 'code> {
  lift: &'state mut Lift<'code>,
  instruction: BlockInstruction<'code>,
  call: &'state Expr,
  depth: usize,
  body: &'state [Stmt],
  origins: &'state StatementOrigins,
}

impl Plan<CallFrameInput<'_, '_>> for PlanCallFrame {
  type Output = Option<(Expr, OperandGroup)>;

  fn plan(&self, input: CallFrameInput<'_, '_>) -> Self::Output {
    if matches!(
      input.instruction.operation,
      Operation::Call {
        arguments: Values {
          count: Arity::Open,
          ..
        },
        ..
      } | Operation::TailCall {
        arguments: Values {
          count: Arity::Open,
          ..
        },
        ..
      }
    ) {
      return open_call::PlanOpenCallFrame.plan(input);
    }
    if let Some(group) = captured_call::PlanCapturedCallFrame.plan(&input) {
      return Some(group);
    }
    let CallFrameInput {
      lift,
      instruction,
      call,
      depth,
      body,
      origins,
    } = input;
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
    let width = arguments + 1;
    let frame = range(callee, callee + width);
    let continuation = instruction.end;
    let hidden = frame & !range(callee, callee + results);
    if lift.optimization != OptimizationLevel::Roundtrip
      || results <= 1
      || width <= 1
      || frame & lift.all_captures == Registers::EMPTY
      || lift.live_subset(continuation, hidden) != Registers::EMPTY
    {
      return None;
    }
    let first = instruction.pc.checked_sub(width)?;
    let index = body.len().checked_sub(width)?;
    let origin = origins.operand_at(index)?;
    // Keep operand evaluation ordered when a later capture makes a result
    // frame observable. The original operand frame must be private here.
    if origin.instruction != first
      || frame & lift.captured_at(first) != Registers::EMPTY
      || lift.has_external_entry(first, continuation)
      || !body[index..]
        .iter()
        .zip(callee..callee + width)
        .all(|(stmt, slot)| {
          matches!(stmt, Stmt::Set(to, from)
          if matches!((to.as_slice(), from.as_slice()), ([Reg(dst)], [_]) if *dst == slot))
        })
    {
      return None;
    }
    let (value, written) = lift.inline_operand(first, instruction.pc, call.clone(), depth)?;
    (written == frame).then_some((
      value,
      OperandGroup {
        origin,
        continuation,
      },
    ))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_open_window_extends_fixed_operands_once() {
    let mut operands = OpenValues::default();
    operands.defer(0, 4, Expr::Varargs);
    let fixed = Values {
      first: 2,
      count: Arity::Fixed(2),
    };
    let open = Values {
      first: 2,
      count: Arity::Open,
    };
    assert!(!operands.accepts(Operation::Return(fixed)));
    assert!(operands.accepts(Operation::Return(open)));
    assert!(operands
      .take(Values {
        first: 5,
        count: Arity::Open
      })
      .is_none());

    let values = operands.take(open).unwrap();
    let [Reg(2), Reg(3), Expr::Spread(last)] = values.as_slice() else {
      panic!("unexpected operands: {values:?}");
    };
    assert!(matches!(last.as_ref(), Expr::Varargs));
    assert!(!operands.is_pending());
    assert!(operands.take(open).is_none());
  }
}
