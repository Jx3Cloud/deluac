//! Classify what must survive the evaluation of a discarded test.
use super::{inverting, may_invoke, Arity, Lift, Operation, RegisterValue, Registers};
use crate::ir::condition::TestStorage;

impl Lift<'_> {
  pub(super) fn skipped_test_frame(&self, pc: usize) -> bool {
    let Some(join) = self.plain_jump_target(pc + 1) else {
      return false;
    };
    if join <= pc + 3 || self.test_storage(pc, pc) != TestStorage::Frame {
      return false;
    }
    let mut next = pc + 2;
    while next + 1 < join {
      if self.plain_jump_target(next) == Some(join) {
        return true;
      }
      if !matches!(
        self.graph.at(next).map(|s| s.operation),
        Some(Operation::Test(_))
      ) || self.plain_jump_target(next + 1) != Some(join)
      {
        break;
      }
      next += 2;
    }
    false
  }

  // Keep the value tested by this term if the branch can enter a
  // callback before writing its result. A later term can supply the
  // last jump in the same short-circuit expression.
  pub(in crate::ir) fn test_storage(&self, first: usize, last: usize) -> TestStorage {
    let Some(producer) = first.checked_sub(1).and_then(|pc| self.graph.at(pc)) else {
      return TestStorage::Discard;
    };
    let Some(test) = self.graph.at(first) else {
      return TestStorage::Discard;
    };
    let copied = matches!(
      producer.operation,
      Operation::Load {
        value: RegisterValue::Copy(_),
        ..
      }
    ) && matches!(
      test.operation,
      Operation::Test(crate::bytecode::Test::Compare { .. })
    );
    if !(copied || inverting(producer) || may_invoke(producer.operation))
      || producer.possible_writes() & test.flow.reads == Registers::EMPTY
    {
      return TestStorage::Discard;
    }
    // Either successor can observe a producer's result, even when the
    // jump goes to a later test in an elseif chain.
    let observes = |at| {
      self
        .graph
        .at(at)
        .is_some_and(|next| may_invoke(next.operation))
    };
    let delayed = self
      .retained_tests
      .as_ref()
      .is_some_and(|tests| tests.results.binary_search(&first).is_ok());
    if ![first, last]
      .into_iter()
      .any(|pc| observes(pc + 2) || self.plain_jump_target(pc + 1).is_some_and(observes))
    {
      return if delayed {
        TestStorage::Result
      } else {
        TestStorage::Discard
      };
    }
    // If the arguments reach the top of the stack then removing
    // the other arm cannot shrink the frame seen by this call.
    if let Operation::Call { arguments, .. } = producer.operation {
      if !matches!(arguments.count, Arity::Fixed(n) if arguments.first + n >= self.f.signature.stack as usize)
      {
        return TestStorage::Frame;
      }
    }
    TestStorage::Result
  }
}
