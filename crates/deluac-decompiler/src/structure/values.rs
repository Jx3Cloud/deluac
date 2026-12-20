//! Recover short-circuit paths that deliver a value to a common register.
use super::ControlFlowGraph;
use crate::bytecode::{
  Arity, BlockInstruction, Exit, InstructionFlow, InstructionGraph, Operand, Operation,
  RegisterCopy, RegisterValue, Store, Test, Values,
};
use crate::pass::Analyze;
use crate::registers::{slot, Registers};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueTest {
  Comparison,
  Register {
    source: usize,
    on_jump_copy: Option<RegisterCopy>,
    jump_on_truthy: bool,
  },
}

impl ValueTest {
  pub fn copied_slot(self) -> Option<usize> {
    match self {
      Self::Register {
        on_jump_copy: Some(copy),
        ..
      } => Some(copy.destination),
      _ => None,
    }
  }

  fn result_on_jump(self) -> Option<usize> {
    match self {
      Self::Register {
        source,
        on_jump_copy,
        ..
      } => Some(on_jump_copy.map_or(source, |copy| copy.destination)),
      Self::Comparison => None,
    }
  }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ValueTerm {
  pub setup: Range<usize>,
  pub taken: usize,
  pub skipped: usize,
  pub literal_on_jump: Option<bool>,
  pub true_operand: Option<Range<usize>>,
  pub test: ValueTest,
}

impl ValueTerm {
  pub fn rejoins(&self) -> bool {
    self.taken == self.skipped
  }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ValueRegion {
  pub terms: Vec<ValueTerm>,
  pub fallback: Range<usize>,
  pub result: usize,
  pub continuation: usize,
  pub has_boolean_tail: bool,
}

#[derive(PartialEq, Eq)]
struct BooleanTail {
  result: usize,
  fallback_end: usize,
  continuation: usize,
}

fn mark_literal_edges(join: usize, terms: &mut [ValueTerm]) -> bool {
  let mut used = false;
  for term in terms {
    // A comparison and several earlier tests can all target this pair.
    if (join - 2..join).contains(&term.taken) {
      term.literal_on_jump = Some(term.taken + 1 == join);
    }
    used |= term.true_operand.is_some() || term.literal_on_jump.is_some();
  }
  used
}

pub(crate) struct AnalyzeValueRegion<'graph, 'code> {
  instructions: &'graph InstructionGraph<'code>,
  blocks: Option<&'graph ControlFlowGraph>,
}

impl<'graph, 'code> AnalyzeValueRegion<'graph, 'code> {
  pub fn new(
    instructions: &'graph InstructionGraph<'code>,
    blocks: Option<&'graph ControlFlowGraph>,
  ) -> Self {
    Self {
      instructions,
      blocks,
    }
  }
}

impl Analyze<Range<usize>> for AnalyzeValueRegion<'_, '_> {
  type Facts = Option<ValueRegion>;

  fn analyze(&self, requested: Range<usize>) -> Self::Facts {
    self.scan(requested, false)
  }
}

impl AnalyzeValueRegion<'_, '_> {
  // A leading literal can jump straight to the boolean pair.
  // The skipped expression may itself select a value before that
  // pair or jump past both loads with its result intact.
  pub(crate) fn skipped_operand(&self, requested: Range<usize>) -> Option<ValueRegion> {
    self.scan(requested, true)
  }

  fn scan(&self, requested: Range<usize>, literal_prefix: bool) -> Option<ValueRegion> {
    let Range { start: first, end } = requested;
    let mut terms = Vec::new();
    let mut start = first;
    let mut tail: Option<BooleanTail> = None;
    let (mut test_pc, mut join) = if literal_prefix {
      (self.end_of_setup(first, end)?, end)
    } else {
      (first, first)
    };
    let has_boolean_tail = loop {
      if terms.len() >= 24 {
        return None;
      }
      let (test, taken, skipped) = self.test_edges(test_pc)?;
      // A test with coincident exits can still be a required operand
      // of an earlier choice. A TESTSET can also write on its jump edge.
      if taken == skipped
        && (skipped >= join
          || test.copied_slot().is_some()
          || !self
            .instructions
            .lift(test_pc + 1)
            .ok()?
            .has_zero_jump_operand())
      {
        return None;
      }
      if taken < skipped || taken > end || taken - first > 192 {
        return None;
      }
      join = join.max(taken);
      // Each jump to a shared literal is an operand at its own position
      // in the chain. The fallbacks may themselves contain more tests.
      let true_operand = if let Some(next) = self.literal_true_tail(skipped, end) {
        if join > next.continuation || tail.as_ref().is_some_and(|old| *old != next) {
          return None;
        }
        join = next.continuation;
        tail = Some(next);
        Some(skipped..skipped + 1)
      } else {
        None
      };
      let next = true_operand.as_ref().map_or(skipped, |operand| operand.end);
      terms.push(ValueTerm {
        setup: start..test_pc,
        taken,
        skipped,
        literal_on_jump: None,
        true_operand,
        test,
      });
      start = next;
      let limit = tail.as_ref().map_or(join, |tail| tail.fallback_end);
      test_pc = self.end_of_setup(start, limit)?;
      if test_pc == limit {
        break tail.is_some();
      }
      // The fallback can be a comparison that writes to the same result
      // as a TESTSET edge or a preceding jump to a literal.
      if let Some(result) = self.comparison_result(test_pc, join) {
        let selected = tail.as_ref().map(|tail| tail.result).or_else(|| {
          // TEST can keep an operand that the term itself produced.
          // A bare register test may instead guard a separate assignment.
          let term = terms.iter().find(|term| term.taken == join)?;
          if term.setup.is_empty() {
            term.test.copied_slot()
          } else {
            term.test.result_on_jump()
          }
        });
        if selected == Some(result) {
          // Early comparisons can jump to the final literal pair even
          // when another edge keeps its result and skips both loads.
          mark_literal_edges(join, &mut terms);
          break true;
        }
      }
      if let Some(next) = self.boolean_tail(test_pc, end) {
        if join > next.continuation || tail.is_some() {
          return None;
        }
        join = next.continuation;
        tail = Some(next);
        break true;
      }
    };

    let (result, fallback_end) = if let Some(tail) = tail {
      if join != tail.continuation {
        return None;
      }
      if !mark_literal_edges(join, &mut terms) && !literal_prefix {
        return None;
      }
      (tail.result, tail.fallback_end)
    } else {
      let term = terms.iter().find(|term| term.taken == join)?;
      (term.test.result_on_jump()?, join)
    };
    Some(ValueRegion {
      terms,
      fallback: start..fallback_end,
      result,
      continuation: join,
      has_boolean_tail,
    })
  }
}

impl AnalyzeValueRegion<'_, '_> {
  fn comparison_result(&self, pc: usize, join: usize) -> Option<usize> {
    if pc + 4 != join {
      return None;
    }
    let (ValueTest::Comparison, taken, skipped) = self.test_edges(pc)? else {
      return None;
    };
    if taken != pc + 3 || skipped != pc + 2 {
      return None;
    }
    let result = self
      .instructions
      .lift(skipped)
      .ok()?
      .boolean_load(false, true)?;
    (self
      .instructions
      .lift(taken)
      .ok()?
      .boolean_load(true, false)
      == Some(result))
    .then_some(result)
  }

  pub(crate) fn is_fixed_argument(&self, start: usize, end: usize, argument: usize) -> bool {
    let mut pc = start;
    let mut open_tail = None;
    while pc <= end.min(start + 32) {
      let Ok(instruction) = self.instructions.lift(pc) else {
        return false;
      };
      if let Operation::Call { arguments, .. } | Operation::TailCall { arguments, .. } =
        instruction.operation
      {
        if uses_fixed_argument(arguments, open_tail, argument) {
          return true;
        }
      }
      if instruction.exit != Exit::Next
        || !instruction
          .value_destination()
          .is_some_and(|slot| slot > argument)
      {
        return false;
      }
      open_tail = instruction.operation.open_result();
      pc = instruction.end;
    }
    false
  }

  fn test_edges(&self, pc: usize) -> Option<(ValueTest, usize, usize)> {
    let instruction = self.instructions.lift(pc).ok()?;
    let test = match instruction.operation {
      Operation::Test(Test::Compare { .. }) => ValueTest::Comparison,
      Operation::Test(Test::Truth {
        register,
        jump_on_truthy,
      }) => ValueTest::Register {
        source: register,
        on_jump_copy: None,
        jump_on_truthy,
      },
      Operation::TestSet(test) => ValueTest::Register {
        source: test.copy.source,
        on_jump_copy: Some(test.copy),
        jump_on_truthy: test.jump_on_truthy()?,
      },
      _ => return None,
    };
    let (jump_pc, skipped) = instruction.exit.branch()?;
    if let Some(blocks) = self.blocks {
      let block = blocks.paired_test_block_at(pc)?;
      let (_, fall, taken) = blocks.paired_jump(block)?;
      return Some((
        test,
        blocks.blocks[taken].words.start,
        blocks.blocks[fall].words.start,
      ));
    }
    let jump = self.instructions.lift(jump_pc).ok()?;
    if !matches!(jump.operation, Operation::Jump) || jump.end != skipped {
      return None;
    }
    Some((test, jump.exit.jump()?, skipped))
  }

  fn end_of_setup(&self, mut pc: usize, join: usize) -> Option<usize> {
    let mut setup = OperandSetup::default();
    while pc < join {
      let instruction = self.instructions.lift(pc).ok()?;
      if setup.advance(instruction, self.instructions.at(pc)?.flow) {
        pc = instruction.end;
      } else if let Some(store) = self.conditional_record(pc, join, setup.fresh_constructors) {
        pc = store;
      } else if let Some(operand_end) = self.nested_operand_end(pc, join) {
        // A nested operand can branch. A pending constructor may have
        // escaped on one of those paths.
        setup = OperandSetup::default();
        pc = operand_end;
      } else {
        return Some(pc);
      }
    }
    (pc == join).then_some(pc)
  }

  // A short-circuit operand in a record field belongs to the constructor
  // until its branches rejoin at the store. None of the intermediate
  // instructions may expose or replace a pending table.
  fn conditional_record(&self, mut pc: usize, end: usize, fresh: Registers) -> Option<usize> {
    let table = fresh.iter().last()?;
    let start = pc;
    let mut join = start;
    while pc < end {
      let instruction = self.instructions.lift(pc).ok()?;
      if let Operation::Store(Store::Field {
        table: receiver,
        value: Operand::Register(value),
        ..
      }) = instruction.operation
      {
        return (join > start && pc == join && receiver == table && value > table).then_some(pc);
      }
      let flow = self.instructions.at(pc)?.flow;
      if flow.reads & fresh != Registers::EMPTY
        || flow
          .successors
          .into_iter()
          .flatten()
          .any(|(_, writes)| writes & fresh != Registers::EMPTY)
      {
        return None;
      }
      if let Some((_, taken, skipped)) = self.test_edges(pc) {
        if taken <= skipped || taken >= end {
          return None;
        }
        join = join.max(taken);
        pc = skipped;
      } else if instruction.value_destination()? > table {
        pc = instruction.end;
      } else {
        return None;
      }
    }
    None
  }

  // A choice can compute a call argument or an index inside the
  // fallback. Its tests belong to the nested operand when every edge
  // rejoins before the instruction that consumes the selected slot.
  fn nested_operand_end(&self, start: usize, end: usize) -> Option<usize> {
    let argument = tested_destination(self.instructions.lift(start).ok()?.operation)?;
    let (mut pc, mut join) = (start, start);
    let mut open_tail = None;
    while pc < end {
      let instruction = self.instructions.lift(pc).ok()?;
      if tested_destination(instruction.operation) == Some(argument) {
        let (_, target, skipped) = self.test_edges(pc)?;
        if target <= skipped || target >= end {
          return None;
        }
        join = join.max(target);
        pc = skipped;
        open_tail = None;
        continue;
      }
      let consumes = match instruction.operation {
        Operation::Call {
          arguments,
          results: Arity::Fixed(1) | Arity::Open,
          ..
        } => uses_fixed_argument(arguments, open_tail, argument),
        // GETTABLE can reuse its receiver. GETTABUP has no receiver
        // temporary and can write directly over its computed key.
        Operation::Load {
          destination,
          value:
            RegisterValue::Field {
              table,
              key: Operand::Register(key),
            },
        } => {
          table == destination
            && (key == argument && destination < key || table == argument && key > argument)
        }
        Operation::Load {
          destination,
          value:
            RegisterValue::UpvalueField {
              key: Operand::Register(key),
              ..
            },
        } => key == argument && destination == key,
        _ => false,
      };
      if consumes && pc >= join {
        return Some(instruction.end);
      }
      if !instruction
        .value_destination()
        .is_some_and(|slot| slot >= argument)
      {
        return None;
      }
      open_tail = instruction.operation.open_result();
      pc = instruction.end;
    }
    None
  }

  fn boolean_tail(&self, skip_pc: usize, end: usize) -> Option<BooleanTail> {
    let skip = self.instructions.lift(skip_pc).ok()?;
    if !matches!(skip.operation, Operation::Jump) {
      return None;
    }
    let target = skip.exit.jump()?;
    let false_value = self.instructions.lift(skip.end).ok()?;
    let result = false_value.boolean_load(false, true)?;
    let true_value = self.instructions.lift(false_value.end).ok()?;
    let join = true_value.end;
    // The skip can be threaded through a jump at the continuation.
    if true_value.boolean_load(true, false) != Some(result)
      || join > end
      || target != join
        && !self
          .instructions
          .lift(join)
          .is_ok_and(|next| next.has_zero_jump_operand() && next.exit == Exit::Jump(target))
    {
      return None;
    }
    Some(BooleanTail {
      result,
      fallback_end: skip_pc,
      continuation: join,
    })
  }

  fn literal_true_tail(&self, pc: usize, end: usize) -> Option<BooleanTail> {
    // In `test and true or fallback`, the truthy path jumps over the
    // fallback to the literal. The fallback itself skips the boolean loads.
    let jump = self.instructions.lift(pc).ok()?;
    if !jump.has_zero_jump_operand() {
      return None;
    }
    let skip = jump.exit.jump()?.checked_sub(2)?;
    if skip <= jump.end {
      return None;
    }
    if let Some(tail) = self.boolean_tail(skip, end) {
      return Some(tail);
    }
    // A final comparison can share the LOADBOOL pair. Its jump is
    // part of the comparison, not an unconditional skip over both loads.
    let join = skip + 3;
    if join > end {
      return None;
    }
    Some(BooleanTail {
      result: self.comparison_result(skip - 1, join)?,
      fallback_end: join,
      continuation: join,
    })
  }
}

#[derive(Default)]
struct OperandSetup {
  fresh_constructors: Registers,
}

impl OperandSetup {
  fn advance(&mut self, instruction: BlockInstruction<'_>, flow: InstructionFlow) -> bool {
    let initialized = match instruction.operation {
      Operation::Store(Store::Field { table, .. }) => slot(table) & self.fresh_constructors,
      Operation::List(batch) => slot(batch.table) & self.fresh_constructors,
      _ => Registers::EMPTY,
    };
    if initialized == Registers::EMPTY
      && !matches!(instruction.operation, Operation::Closure { .. })
      && instruction.value_destination().is_none()
    {
      return false;
    }
    let [Some((_, writes)), None] = flow.successors else {
      return false;
    };
    // A constructor belongs to this operand until its register is reused
    // or the table is read by something other than its initialization.
    self.fresh_constructors &= !(writes | (flow.reads & !initialized));
    match instruction.operation {
      Operation::NewTable { target, .. } => self.fresh_constructors |= slot(target),
      Operation::Call { callee, .. } => self.fresh_constructors &= Registers::below(callee),
      _ => {}
    }
    true
  }
}

fn uses_fixed_argument(arguments: Values, open_tail: Option<usize>, argument: usize) -> bool {
  let fixed_end = match arguments.count {
    Arity::Fixed(count) => Some(arguments.first + count),
    // Only slots below the final producer are fixed arguments.
    Arity::Open => open_tail,
  };
  fixed_end.is_some_and(|end| (arguments.first..end).contains(&argument))
}

fn tested_destination(operation: Operation<'_>) -> Option<usize> {
  match operation {
    Operation::Test(Test::Truth { register, .. }) => Some(register),
    Operation::TestSet(test) => Some(test.copy.destination),
    _ => None,
  }
}
