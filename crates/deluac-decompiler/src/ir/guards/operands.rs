//! Recognize branches that compute an operand before the next guard test.

use super::{Expr, Lift, Stmt};
use crate::bytecode::{Arity, Exit, Operation, RegisterValue, Test, Values};
use crate::pass::{Analyze, Transform};
use crate::registers::Registers;
use crate::structure::AnalyzeValueRegion;
use std::ops::Range;

pub(super) struct AnalyzeBooleanOperand {
  pub stop: usize,
}

impl Analyze<(&Lift<'_>, usize)> for AnalyzeBooleanOperand {
  type Facts = Option<usize>;

  fn analyze(&self, (lift, test): (&Lift<'_>, usize)) -> Self::Facts {
    // Both branches load a boolean in the same slot. Resume at the
    // consumer so the enclosing guard still sees the comparison or call.
    let consumer_pc = test + 4;
    if consumer_pc >= self.stop {
      return None;
    }
    let jump = lift.graph.lift(test + 1).ok()?;
    let skipped = lift.graph.lift(test + 2).ok()?;
    let taken = lift.graph.lift(test + 3).ok()?;
    let consumer = lift.graph.lift(consumer_pc).ok()?;
    let (
      Operation::Load {
        destination,
        value: RegisterValue::Boolean(left),
      },
      Operation::Load {
        destination: other,
        value: RegisterValue::Boolean(right),
      },
    ) = (skipped.operation, taken.operation)
    else {
      return None;
    };
    let consumed = match consumer.operation {
      Operation::Call {
        arguments: Values {
          first,
          count: Arity::Fixed(count),
        },
        results: Arity::Fixed(1),
        ..
      } => consumer_pc + 1 < self.stop && (first..first + count).contains(&destination),
      Operation::Test(Test::Compare { .. }) => {
        lift.graph.at(consumer_pc)?.flow.reads.contains(destination)
          && lift.dead_on_edges(consumer_pc, crate::registers::slot(destination))
      }
      _ => false,
    };
    (matches!(jump.operation, Operation::Jump)
      && jump.exit == Exit::Jump(taken.pc)
      && skipped.exit == Exit::Jump(consumer_pc)
      && taken.exit == Exit::Next
      && destination == other
      && left != right
      && consumed
      && !lift.has_external_entry(test, consumer_pc))
    .then_some(consumer_pc)
  }
}

pub(super) struct AnalyzeChoiceOperand {
  pub stop: usize,
}

impl Analyze<(&Lift<'_>, usize)> for AnalyzeChoiceOperand {
  type Facts = Option<usize>;

  fn analyze(&self, (lift, test): (&Lift<'_>, usize)) -> Self::Facts {
    let value =
      AnalyzeValueRegion::new(&lift.graph, lift.blocks.as_ref()).analyze(test..self.stop)?;
    let join = value.continuation;
    // Keep the short-circuit jumps in the setup of the consuming test.
    let consumer = match lift.graph.lift(join).ok()?.operation {
      Operation::Test(Test::Compare { .. })
        if lift.graph.at(join)?.flow.reads.contains(value.result) =>
      {
        join
      }
      // A short-circuit argument joins at CALL. Its result must
      // feed the next guard before we can include the call setup.
      Operation::Call {
        callee,
        arguments: Values {
          first,
          count: Arity::Fixed(count),
        },
        results: Arity::Fixed(1),
      } if (first..first + count).contains(&value.result)
        && matches!(
          lift.graph.lift(join + 1).ok()?.operation,
          Operation::Test(_)
        )
        && lift.graph.at(join + 1)?.flow.reads.contains(callee) =>
      {
        join + 1
      }
      // A short-circuit expression can supply the receiver of a
      // method. SELF starts its call frame in the selected slot.
      Operation::Method {
        destination,
        receiver,
        ..
      } if receiver == value.result && destination == receiver => {
        let mut pc = join + 1;
        loop {
          if pc >= self.stop {
            return None;
          }
          let step = lift.graph.lift(pc).ok()?;
          if matches!(step.operation, Operation::Call {
              callee, results: Arity::Fixed(1), ..
            } if callee == receiver)
          {
            let guard = step.end;
            if !matches!(lift.graph.lift(guard).ok()?.operation, Operation::Test(_))
              || !lift.graph.at(guard)?.flow.reads.contains(receiver)
            {
              return None;
            }
            break guard;
          }
          if step.exit != Exit::Next || step.value_destination()? < receiver + 2 {
            return None;
          }
          pc = step.end;
        }
      }
      _ if lift.tests_choice_field(join, value.result) => join + 1,
      _ => return None,
    };
    (consumer < self.stop
      && matches!(
        lift.graph.lift(consumer + 1).ok()?.operation,
        Operation::Jump
      )
      && !lift.has_external_entry(test, consumer + 1))
    .then_some(consumer)
  }
}

pub(super) struct FoldConstructorOperand {
  pub instructions: Range<usize>,
  pub captured: Registers,
}

impl Transform<(&Lift<'_>, Vec<Stmt>, Expr)> for FoldConstructorOperand {
  type Output = Option<(Expr, Registers)>;

  fn apply(&self, (lift, mut setup, mut operand): (&Lift<'_>, Vec<Stmt>, Expr)) -> Self::Output {
    if !setup
      .iter()
      .all(|stmt| matches!(stmt, Stmt::Set(..) | Stmt::List(..)))
    {
      return None;
    }
    // The expression can hide writes that the simplifier removes. Keep
    // their original slots for the caller's liveness check on each edge.
    let written = lift.graph.possible_writes(self.instructions.clone())?;
    if written & self.captured != Registers::EMPTY {
      return None;
    }
    // A constructor can be copied from a temporary into a parameter.
    // The synthetic return only needs the temporary. Leave the original
    // destination in `written` so a live assignment still prevents folding.
    if let (Some(Stmt::Set(to, from)), Expr::Reg(output)) = (setup.last(), &mut operand) {
      if let ([Expr::Reg(dst)], [Expr::Reg(src)]) = (to.as_slice(), from.as_slice()) {
        if dst == output && src > dst && written.contains(*src) {
          *output = *src;
          setup.pop();
        }
      }
    }
    setup.push(Stmt::synthetic_return(vec![operand]));
    crate::simplify::block(
      &mut setup,
      lift.f,
      self.captured,
      Registers::below(usize::from(lift.f.signature.parameters)),
      lift.optimization,
      Default::default(),
    );
    let [Stmt::Return { values, .. }] = setup.as_mut_slice() else {
      return None;
    };
    Some((values.pop()?, written))
  }
}
