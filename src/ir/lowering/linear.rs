//! Lower straight-line runs while preserving operand and open-result order.

use super::super::assignments::{LiftNilAssignment, NilAssignment};
use super::super::constructors::{ConstructorInput, LiftConstructor};
use super::super::local_layout::AnalyzeStoredLocalScope;
use super::super::method::{LiftMethodOperands, MethodCallInput, MethodSetup, PlanMethodCall};
use super::super::stack::{LiftStackOperation, StackInput, StackOutput};
use super::super::{Capture, Expr, LocalScopeEnd, Stmt};
use super::schedule::ScheduledInstruction;
use super::{spend_step, Boundary, GroupInput, PublishStatement, StatementEdit};
use crate::bytecode::{Op, Operand, Operation, RegisterValue, Test};
use crate::dialect::{ClosureTarget, EntryNils};
use crate::pass::{Analyze, Plan, Transform};
use crate::source::OptimizationLevel;

pub(super) struct LowerLinearBlock;

impl<'code> Transform<(GroupInput<'_, 'code>, &[ScheduledInstruction<'code>])>
  for LowerLinearBlock
{
  type Output = Option<Boundary>;

  fn apply(
    &self,
    (context, run): (GroupInput<'_, 'code>, &[ScheduledInstruction<'code>]),
  ) -> Self::Output {
    let GroupInput {
      lift,
      bounds,
      state,
    } = context;
    let track_assignments = lift.tracks_assignment_operands();
    let mut continuation = run.first()?.instruction.pc;
    for (index, &entry) in run.iter().enumerate() {
      if entry.instruction.pc >= bounds.end {
        break;
      }
      if index != 0 {
        spend_step(lift)?;
      }
      state.begin_instruction(entry, track_assignments)?;
      let progress = lower_statement(
        GroupInput {
          lift,
          bounds,
          state,
        },
        entry,
      )?;
      match progress {
        Boundary::Continue(next) if next == entry.instruction.end => continuation = next,
        _ => return Some(progress),
      }
    }
    Some(Boundary::Continue(continuation))
  }
}

fn lower_statement<'code>(
  context: GroupInput<'_, 'code>,
  entry: ScheduledInstruction<'code>,
) -> Option<Boundary> {
  let GroupInput {
    lift,
    bounds,
    state,
  } = context;
  let instruction = entry.instruction;
  let pc = instruction.pc;
  let mut next = instruction.end;
  let mut completed_constructor = false;
  let statement = match instruction.operation {
    Operation::Load { destination, value } => {
      if matches!(value, RegisterValue::Global(_))
        && matches!(lift.ins(next), Some((Op::CheckGlobal, ..)))
      {
        let after = super::declarations::global_declaration(lift, pc, bounds.end, &mut state.body)?;
        state.origins.replace_suffix(state.body.len(), false);
        state
          .origins
          .finish_instruction(after, state.body.len(), false, false);
        return Some(Boundary::Continue(after));
      }
      if pc == 0
        && lift.optimization == OptimizationLevel::Roundtrip
        && lift.f.compiler.entry_nils == EntryNils::Implicit
      {
        // The initial declarations have no LOADNIL in Lua 5.1.
        let first = lift.f.argument_slots();
        if destination >= first + 2 {
          if let Some((continuation, [_, scope])) =
            lift.scoped_field_assignment(pc, bounds.end, first, destination - 1)
          {
            state.body.push(scope);
            return Some(Boundary::Continue(continuation));
          }
        }
      }
      lift.lift_register_load(destination, value, &state.body, pc, bounds)?
    }
    Operation::Store(store) => {
      let value_start = state
        .body
        .len()
        .checked_sub(1)
        .and_then(|index| state.origins.operand_at(index))
        .map(|origin| origin.instruction);
      let mut statement = lift.lift_store(store, pc, bounds, &state.body, value_start);
      if lift.optimization == OptimizationLevel::Roundtrip {
        if let Some((group, record)) =
          lift.captured_record(instruction, &state.origins, &state.body, &statement)
        {
          completed_constructor = true;
          next = state.replace_operand_group(group, true);
          statement = record.at_operands(group.origin.instruction..next);
        }
        if let Some((start, bindings)) = (AnalyzeStoredLocalScope {
          next,
          end: bounds.end,
        })
        .analyze((lift, &state.body, &state.origins, &statement))
        {
          let mut inner = state.body.split_off(start);
          inner.push(statement);
          state
            .body
            .push(Stmt::Locals(bindings, inner, LocalScopeEnd::Inferred));
          state.offsets.retain(|_, &mut index| index <= start);
          state
            .origins
            .finish_instruction(next, state.body.len(), false, false);
          return Some(Boundary::Continue(next));
        }
      }
      statement
    }
    Operation::Clear { first, last } => {
      match (LiftNilAssignment {
        lift,
        pc,
        end: bounds.end,
      })
      .apply((first, last))?
      {
        NilAssignment::Assignment(statement) => statement.at_operands(pc..next),
        NilAssignment::Split { prefix, operand } => {
          state.body.push(prefix);
          state.origins.restart_operands(state.body.len(), pc);
          operand.at_operands(pc..next)
        }
        NilAssignment::Scoped {
          statements,
          continuation,
        } => {
          state.body.extend(statements);
          return Some(Boundary::Continue(continuation));
        }
      }
    }
    Operation::NewTable { .. } | Operation::List(_) => {
      let step = LiftConstructor.apply(ConstructorInput {
        lift,
        instruction,
        end: bounds.end,
        operands: &mut state.operands,
        body: &state.body,
        origins: &state.origins,
      })?;
      if let Some(slot) = step.starts_constructor {
        state.origins.record_constructor(slot, state.body.len(), pc);
      }
      if let Some(group) = step.replaced_prefix {
        completed_constructor = true;
        next = state.replace_operand_group(group, true);
      }
      let start = step
        .replaced_prefix
        .map_or(pc, |group| group.origin.instruction);
      step.statement.at_operands(start..next)
    }
    Operation::Method {
      destination,
      receiver,
      key,
    } => {
      let mut setup = MethodSetup {
        destination,
        receiver,
        key,
      };
      let loaded_name = state
        .body
        .last()
        .filter(|_| pc > bounds.start)
        .and_then(|previous| setup.loaded_name(lift, pc, previous));
      if let Some(name) = loaded_name {
        setup.key = Operand::Constant(name);
        state.body.pop();
        state.origins.replace_suffix(state.body.len(), false);
      }
      if let Some(group) = PlanMethodCall.plan(MethodCallInput {
        lift,
        setup,
        pc,
        bounds,
        preceding: state.body.last().filter(|_| loaded_name.is_none()),
      }) {
        if group.consumes_receiver {
          state.body.pop();
          state.origins.replace_suffix(state.body.len(), false);
        }
        // The method's results can supply a staged field assignment.
        // Retain the start of its setup across the grouped instructions.
        let returns_values = matches!(group.statement, Stmt::Set(..));
        let tracked = returns_values && state.origins.operand_at(state.body.len()).is_some();
        state
          .body
          .push(group.statement.at_operands(pc..group.continuation));
        state.origins.finish_instruction(
          group.continuation,
          state.body.len(),
          tracked,
          returns_values,
        );
        return Some(Boundary::Continue(group.continuation));
      }
      let [receiver, lookup] = LiftMethodOperands.apply(setup);
      // Both assignments come from the same SELF instruction.
      state.body.push(receiver.at_operands(pc..next));
      lookup.at_operands(pc..next)
    }
    Operation::Call { .. } | Operation::Vararg(_) => {
      return LowerStack.apply((
        GroupInput {
          lift,
          bounds,
          state,
        },
        entry,
      ));
    }
    Operation::ToClose(slot) => {
      super::declarations::mark_close(lift, state, slot)?;
      return Some(Boundary::Continue(next));
    }
    Operation::Close(base) => {
      let Some(close) = lift.lift_local_close(pc, next, bounds.end, base, &state.body) else {
        return Some(Boundary::Continue(next));
      };
      close
    }
    Operation::Closure {
      target,
      prototype,
      bindings,
    } => {
      let captures = bindings
        .iter()
        .map(|binding| match binding.ok()? {
          Capture::Local(index) if index < usize::from(lift.f.signature.stack) => {
            Some(Capture::Local(index))
          }
          Capture::Up(index) if index < usize::from(lift.f.signature.upvalues) => {
            Some(Capture::Up(index))
          }
          _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
      super::declarations::mark_constants(
        &mut state.body,
        &captures,
        lift.f.children.get(prototype)?.upvalue_kinds,
      );
      Stmt::assign(
        vec![Expr::Reg(target)],
        vec![Expr::Closure {
          base: target,
          prototype,
          // In Lua 5.2 and 5.3 a closure always starts in a fresh slot. A
          // self-capture therefore declares a recursive local function.
          recursive_declaration: lift.f.compiler.closure_target == ClosureTarget::FreshSlot
            && captures.contains(&Capture::Local(target)),
          captures,
          tested: lift.graph.lift(next).is_ok_and(|i| match i.operation {
            Operation::Test(Test::Truth { register, .. }) => register == target,
            Operation::TestSet(test) => test.copy.source == target,
            _ => false,
          }),
        }],
      )
      .at_operands(pc..next)
    }
    _ => return None,
  };
  PublishStatement.apply((
    GroupInput {
      lift,
      bounds,
      state,
    },
    StatementEdit {
      instruction: entry,
      statement,
      next,
      completed_constructor,
    },
  ))
}

pub(super) struct LowerStack;

impl<'code> Transform<(GroupInput<'_, 'code>, ScheduledInstruction<'code>)> for LowerStack {
  type Output = Option<Boundary>;

  fn apply(
    &self,
    (context, entry): (GroupInput<'_, 'code>, ScheduledInstruction<'code>),
  ) -> Self::Output {
    let GroupInput {
      lift,
      bounds,
      state,
    } = context;
    let step = LiftStackOperation.apply(StackInput {
      lift,
      instruction: entry.instruction,
      bounds,
      operands: &mut state.operands,
      body: &state.body,
      origins: &state.origins,
    })?;
    let start = step
      .consumed_prefix
      .map_or(entry.instruction.pc, |group| group.origin.instruction);
    let next = step.consumed_prefix.map_or(step.continuation, |group| {
      state.replace_operand_group(group, false)
    });
    match step.output {
      StackOutput::Statement(statement) => PublishStatement.apply((
        GroupInput {
          lift,
          bounds,
          state,
        },
        StatementEdit {
          instruction: entry,
          statement: statement.at_operands(start..entry.instruction.end),
          next,
          completed_constructor: false,
        },
      )),
      StackOutput::OpenResult => {
        state.origins.advance(next, state.body.len());
        Some(Boundary::Continue(next))
      }
      StackOutput::Empty => Some(Boundary::Continue(next)),
    }
  }
}
