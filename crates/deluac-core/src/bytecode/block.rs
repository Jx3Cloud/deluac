//! Ordered operations and exits that can be read without recovering Lua regions.
use super::{fields, jump_target, InstructionGraph, FIELDS_PER_SETLIST};
use super::{Arithmetic, Fields, Op, Operand, Signature, Word};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
  Local(usize),
  Up(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arity {
  Fixed(usize),
  Open,
}

impl Arity {
  fn biased(operand: usize) -> Self {
    match operand.checked_sub(1) {
      Some(count) => Self::Fixed(count),
      None => Self::Open,
    }
  }

  fn list(operand: usize) -> Self {
    if operand == 0 {
      Self::Open
    } else {
      Self::Fixed(operand)
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Values {
  pub first: usize,
  pub count: Arity,
}

#[derive(Clone, Copy)]
pub struct ListBatch {
  pub table: usize,
  pub offset: usize,
  pub values: Values,
}

impl ListBatch {
  pub fn reads_fixed_operand(self, register: usize) -> bool {
    match self.values.count {
      Arity::Fixed(count) => (self.values.first..self.values.first + count).contains(&register),
      Arity::Open => false,
    }
  }
}

#[derive(Clone, Copy)]
pub enum Operation<'a> {
  Load {
    destination: usize,
    value: RegisterValue,
  },
  Clear {
    first: usize,
    last: usize,
  },
  Store(Store),
  Method {
    destination: usize,
    receiver: usize,
    key: Operand,
  },
  NewTable {
    target: usize,
    record_capacity: u64,
  },
  Jump,
  Test(Test),
  TestSet(TestSet),
  Call {
    callee: usize,
    arguments: Values,
    results: Arity,
  },
  TailCall {
    callee: usize,
    arguments: Values,
  },
  Return(Values),
  ForStep(usize),
  ForPrepare(usize),
  IteratorStep {
    base: usize,
    results: usize,
  },
  List(ListBatch),
  Close(usize),
  ToClose(usize),
  CheckGlobal(usize, usize),
  Closure {
    target: usize,
    prototype: usize,
    bindings: ClosureBindings<'a>,
  },
  Vararg(Values),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unary {
  Minus,
  BitNot,
  Not,
  Length,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegisterValue {
  Copy(usize),
  Constant(usize),
  Boolean(bool),
  Upvalue(usize),
  Global(usize),
  UpvalueField {
    index: usize,
    key: Operand,
  },
  Field {
    table: usize,
    key: Operand,
  },
  Arithmetic {
    operator: Arithmetic,
    left: Operand,
    right: Operand,
  },
  Unary {
    operator: Unary,
    register: usize,
  },
  Concat {
    first: usize,
    last: usize,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
  UpvalueField {
    index: usize,
    key: Operand,
    value: Operand,
  },
  Global {
    name: usize,
    source: usize,
  },
  Upvalue {
    index: usize,
    source: usize,
  },
  Field {
    table: usize,
    key: Operand,
    value: Operand,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
  Equal,
  Less,
  LessEqual,
}

impl Comparison {
  pub fn symbol(self) -> &'static str {
    match self {
      Self::Equal => "==",
      Self::Less => "<",
      Self::LessEqual => "<=",
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
  Compare {
    operator: Comparison,
    left: Operand,
    right: Operand,
    sense: usize,
  },
  Truth {
    register: usize,
    jump_on_truthy: bool,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisterCopy {
  pub source: usize,
  pub destination: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TestSet {
  pub copy: RegisterCopy,
  sense: usize,
}

impl TestSet {
  // The VM compares this field to l_isfalse, which can only be 0 or 1.
  // Other values make the copy edge unconditional.
  pub fn jump_on_truthy(self) -> Option<bool> {
    match self.sense {
      0 => Some(false),
      1 => Some(true),
      _ => None,
    }
  }
}

impl Operation<'_> {
  fn value_destination(self, exit: Exit) -> Option<usize> {
    match self {
      Operation::Load { destination, .. } if exit == Exit::Next => Some(destination),
      Operation::Clear { first, .. } => Some(first),
      Operation::Method { destination, .. } => Some(destination),
      Operation::NewTable { target, .. } => Some(target),
      Operation::Call {
        callee,
        results: Arity::Open | Arity::Fixed(1),
        ..
      } => Some(callee),
      Operation::Vararg(Values {
        first,
        count: Arity::Open | Arity::Fixed(1),
      }) => Some(first),
      _ => None,
    }
  }

  // Calls and list stores also read their base register, before the open values.
  pub fn open_input(self) -> Option<usize> {
    match self {
      Self::Call {
        callee,
        arguments: Values {
          count: Arity::Open, ..
        },
        ..
      }
      | Self::TailCall {
        callee,
        arguments: Values {
          count: Arity::Open, ..
        },
      } => Some(callee),
      Self::List(ListBatch {
        table,
        values: Values {
          count: Arity::Open, ..
        },
        ..
      }) => Some(table),
      Self::Return(Values {
        first,
        count: Arity::Open,
      }) => Some(first),
      _ => None,
    }
  }

  pub fn open_result(self) -> Option<usize> {
    match self {
      Self::Call {
        callee,
        results: Arity::Open,
        ..
      } => Some(callee),
      Self::Vararg(Values {
        first,
        count: Arity::Open,
      }) => Some(first),
      _ => None,
    }
  }
}

/// Invalid operands or boundaries in a normalized block of instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BlockError {
  #[error("unexpected closure binding")]
  InvalidCapture,
  #[error("instruction outside prototype")]
  OutsidePrototype,
  #[error("missing SETLIST data")]
  MissingSetListData,
  #[error("unknown child prototype or missing closure binding")]
  InvalidClosure,
  #[error("invalid jump")]
  InvalidJump,
  #[error("unknown instruction or branch into instruction data")]
  InvalidInstruction,
  #[error("branch into instruction data")]
  SplitInstruction,
}

#[derive(Clone, Copy)]
pub struct ClosureBindings<'a>(&'a [Word]);

impl ClosureBindings<'_> {
  pub fn iter(&self) -> impl Iterator<Item = Result<Capture, BlockError>> + '_ {
    self.0.iter().map(|&word| match fields(word) {
      (Op::Move, _, index, ..) => Ok(Capture::Local(index)),
      (Op::GetUpval, _, index, ..) => Ok(Capture::Up(index)),
      _ => Err(BlockError::InvalidCapture),
    })
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
  Next,
  Jump(usize),
  Branch { taken: usize, skipped: usize },
  Return,
  // Native callees can resume at the following RETURN.
  TailCall { resume: usize },
}

impl Exit {
  pub fn jump(self) -> Option<usize> {
    match self {
      Self::Jump(target) | Self::Branch { taken: target, .. } => Some(target),
      _ => None,
    }
  }

  pub fn branch(self) -> Option<(usize, usize)> {
    match self {
      Self::Branch { taken, skipped } => Some((taken, skipped)),
      _ => None,
    }
  }
}

#[derive(Clone, Copy)]
pub struct BlockInstruction<'a> {
  pub pc: usize,
  pub end: usize,
  word: Word,
  pub operation: Operation<'a>,
  pub exit: Exit,
}

impl BlockInstruction<'_> {
  pub fn has_structured_operands(&self, signature: Signature, constants: usize) -> bool {
    let register = |slot| slot < usize::from(signature.stack);
    let constant = |index| index < constants;
    let upvalue = |index| index < usize::from(signature.upvalues);
    let operand = |operand| match operand {
      Operand::Register(slot) => register(slot),
      Operand::Constant(index) => constant(index),
    };
    let window = |first, count| match count {
      Arity::Fixed(count) if count > 0 => register(first + count - 1),
      _ => true,
    };
    match self.operation {
      Operation::Load { destination, value } => {
        register(destination)
          && match value {
            RegisterValue::Copy(source)
            | RegisterValue::Unary {
              register: source, ..
            } => register(source),
            RegisterValue::Constant(index) | RegisterValue::Global(index) => constant(index),
            RegisterValue::Boolean(_) => true,
            RegisterValue::Upvalue(index) => upvalue(index),
            RegisterValue::UpvalueField { index, key } => upvalue(index) && operand(key),
            RegisterValue::Field { table, key } => register(table) && operand(key),
            RegisterValue::Arithmetic { left, right, .. } => operand(left) && operand(right),
            RegisterValue::Concat { first, last } => register(first) && register(last),
          }
      }
      Operation::Clear { first, last } => register(first) && register(last),
      Operation::Store(store) => match store {
        Store::Global { name, source } => constant(name) && register(source),
        Store::Upvalue { index, source } => upvalue(index) && register(source),
        Store::UpvalueField { index, key, value } => {
          upvalue(index) && operand(key) && operand(value)
        }
        Store::Field { table, key, value } => register(table) && operand(key) && operand(value),
      },
      Operation::Method {
        destination,
        receiver,
        key,
      } => register(destination + 1) && register(receiver) && operand(key),
      // CLOSE names the start of a suffix. At a terminal label that
      // suffix can be empty, even when the preceding slot is captured.
      Operation::Close(base) => base <= usize::from(signature.stack),
      Operation::NewTable { target, .. }
      | Operation::ToClose(target)
      | Operation::CheckGlobal(target, _)
      | Operation::Closure { target, .. } => register(target),
      Operation::Jump => true,
      Operation::Test(Test::Compare { left, right, .. }) => operand(left) && operand(right),
      Operation::Test(Test::Truth {
        register: tested, ..
      }) => register(tested),
      Operation::TestSet(test) => register(test.copy.source) && register(test.copy.destination),
      Operation::Call {
        callee,
        arguments,
        results,
      } => register(callee) && window(arguments.first, arguments.count) && window(callee, results),
      Operation::TailCall { callee, arguments } => {
        // A tail call has no result window. Preserve the existing check
        // on a nonzero C operand when deciding whether it can be lifted.
        register(callee)
          && window(arguments.first, arguments.count)
          && window(callee, Arity::biased(fields(self.word).3))
      }
      Operation::Return(values) | Operation::Vararg(values) => {
        (values.count == Arity::Fixed(0) || register(values.first))
          && window(values.first, values.count)
      }
      Operation::List(batch) => {
        register(batch.table) && window(batch.values.first, batch.values.count)
      }
      Operation::ForPrepare(_) | Operation::ForStep(_) | Operation::IteratorStep { .. } => false,
    }
  }

  pub fn value_destination(&self) -> Option<usize> {
    self.operation.value_destination(self.exit)
  }

  // Compiler layout patterns require the canonical encodings.
  pub fn boolean_load(&self, value: bool, skip: bool) -> Option<usize> {
    match fields(self.word) {
      (Op::LoadBool, destination, literal, skips, _)
        if literal == usize::from(value) && skips == usize::from(skip) =>
      {
        Some(destination)
      }
      _ => None,
    }
  }

  pub fn has_zero_jump_operand(&self) -> bool {
    matches!(fields(self.word), (Op::Jmp, 0, ..))
  }
}

impl super::GraphInstruction<'_> {
  pub fn value_destination(&self) -> Option<usize> {
    self.operation.value_destination(self.exit)
  }
}

impl<'a> InstructionGraph<'a> {
  pub fn value_destination(&self, pc: usize) -> Option<usize> {
    self.at(pc)?.value_destination()
  }

  /// Operand layout for a binary arithmetic instruction. Return the RK
  /// encoding so callers can compare slots across adjacent instructions.
  pub fn arithmetic(&self, pc: usize) -> Option<(usize, usize, usize)> {
    match self.at(pc)?.operation {
      Operation::Load {
        destination,
        value: RegisterValue::Arithmetic { left, right, .. },
      } => Some((destination, left.encoded(), right.encoded())),
      _ => None,
    }
  }

  pub fn test_set(&self, pc: usize) -> Option<TestSet> {
    match self.at(pc)?.operation {
      Operation::TestSet(test) => Some(test),
      _ => None,
    }
  }

  pub fn lift(&self, pc: usize) -> Result<BlockInstruction<'a>, BlockError> {
    let word = *self.code.get(pc).ok_or(BlockError::OutsidePrototype)?;
    let instruction = self.at(pc).ok_or_else(|| match fields(word) {
      (Op::SetList, _, _, 0, _) => BlockError::MissingSetListData,
      (Op::Closure, ..) => BlockError::InvalidClosure,
      (Op::Jmp | Op::ForLoop | Op::ForPrep, ..) => BlockError::InvalidJump,
      _ => BlockError::InvalidInstruction,
    })?;
    Ok(BlockInstruction {
      pc,
      end: instruction.end,
      word,
      operation: instruction.operation,
      exit: instruction.exit,
    })
  }

  pub fn lift_block(
    &self,
    range: Range<usize>,
  ) -> impl Iterator<Item = Result<BlockInstruction<'a>, BlockError>> + '_ {
    let mut pc = range.start;
    std::iter::from_fn(move || {
      if pc >= range.end {
        return None;
      }
      let instruction = self.lift(pc).and_then(|instruction| {
        (instruction.end <= range.end)
          .then_some(instruction)
          .ok_or(BlockError::SplitInstruction)
      });
      pc = instruction
        .as_ref()
        .map_or(range.end, |instruction| instruction.end);
      Some(instruction)
    })
  }
}

pub(super) fn decode<'a>(
  code: &'a super::NormalizedCode<'_>,
  pc: usize,
  end: usize,
  (op, a, b, c, bx): Fields,
) -> Option<(Operation<'a>, Exit)> {
  let arguments = || Values {
    first: a + 1,
    count: Arity::biased(b),
  };
  let load = |value| Operation::Load {
    destination: a,
    value,
  };
  let rk = Operand::decode;
  let operation = match op {
    Op::Move => load(RegisterValue::Copy(b)),
    Op::LoadK => load(RegisterValue::Constant(bx)),
    Op::LoadKx => load(RegisterValue::Constant(code[pc + 1].extra()?)),
    Op::GetTabUp => load(RegisterValue::UpvalueField {
      index: b,
      key: rk(c),
    }),
    Op::SetTabUp => Operation::Store(Store::UpvalueField {
      index: a,
      key: rk(b),
      value: rk(c),
    }),
    Op::LoadBool => load(RegisterValue::Boolean(b != 0)),
    Op::LoadNil => Operation::Clear { first: a, last: b },
    Op::GetUpval => load(RegisterValue::Upvalue(b)),
    Op::GetGlobal => load(RegisterValue::Global(bx)),
    Op::GetTable => load(RegisterValue::Field {
      table: b,
      key: rk(c),
    }),
    Op::SetGlobal => Operation::Store(Store::Global {
      name: bx,
      source: a,
    }),
    Op::SetUpval => Operation::Store(Store::Upvalue {
      index: b,
      source: a,
    }),
    Op::SetTable => Operation::Store(Store::Field {
      table: a,
      key: rk(b),
      value: rk(c),
    }),
    Op::NewTable => Operation::NewTable {
      target: a,
      // A logarithmic hash size replaced the floating byte in Lua 5.4.
      record_capacity: if code.version.table_layout().uses_offsets() {
        if c == 0 {
          0
        } else {
          1u64 << (c - 1)
        }
      } else {
        match c >> 3 {
          0 => c as u64,
          exponent => (1u64 << (exponent - 1)).saturating_mul((8 + (c & 7)) as u64),
        }
      },
    },
    Op::Method => Operation::Method {
      destination: a,
      receiver: b,
      key: rk(c),
    },
    Op::Arithmetic(operator) => load(RegisterValue::Arithmetic {
      operator,
      left: rk(b),
      right: rk(c),
    }),
    Op::Unm | Op::Bnot | Op::Not | Op::Len => load(RegisterValue::Unary {
      operator: match op {
        Op::Unm => Unary::Minus,
        Op::Bnot => Unary::BitNot,
        Op::Not => Unary::Not,
        _ => Unary::Length,
      },
      register: b,
    }),
    Op::Concat => load(RegisterValue::Concat { first: b, last: c }),
    Op::Jmp => Operation::Jump,
    Op::Eq | Op::Lt | Op::Le => Operation::Test(Test::Compare {
      operator: match op {
        Op::Eq => Comparison::Equal,
        Op::Lt => Comparison::Less,
        _ => Comparison::LessEqual,
      },
      left: rk(b),
      right: rk(c),
      sense: a,
    }),
    Op::Test => Operation::Test(Test::Truth {
      register: a,
      jump_on_truthy: c != 0,
    }),
    Op::TestSet => Operation::TestSet(TestSet {
      copy: RegisterCopy {
        source: b,
        destination: a,
      },
      sense: c,
    }),
    Op::Call => Operation::Call {
      callee: a,
      arguments: arguments(),
      results: Arity::biased(c),
    },
    Op::TailCall => Operation::TailCall {
      callee: a,
      arguments: arguments(),
    },
    Op::Return => Operation::Return(Values {
      first: a,
      count: Arity::biased(b),
    }),
    Op::ForLoop => Operation::ForStep(a),
    Op::ForPrep => Operation::ForPrepare(a),
    Op::TForLoop => Operation::IteratorStep {
      base: a,
      results: c,
    },
    Op::SetList => Operation::List(ListBatch {
      table: a,
      offset: if code.version.table_layout().uses_offsets() {
        c.checked_sub(1)?
      } else {
        let block = if c == 0 { code[pc + 1].extra()? } else { c };
        block.checked_sub(1)?.checked_mul(FIELDS_PER_SETLIST)?
      },
      values: Values {
        first: a + 1,
        count: Arity::list(b),
      },
    }),
    Op::Close => Operation::Close(a),
    Op::Tbc => Operation::ToClose(a),
    Op::CheckGlobal => Operation::CheckGlobal(a, b),
    Op::Closure => Operation::Closure {
      target: a,
      prototype: bx,
      bindings: ClosureBindings(&code[pc + 1..end]),
    },
    Op::Vararg => Operation::Vararg(Values {
      first: a,
      count: Arity::biased(b),
    }),
    Op::LoadNilCount
    | Op::JmpClose
    | Op::TForCall
    | Op::TForJump
    | Op::ExtraArg
    | Op::ExtraConstant
    | Op::Block => return None,
  };
  let exit = match operation {
    Operation::Load {
      value: RegisterValue::Boolean(_),
      ..
    } if c != 0 => Exit::Jump(end + 1),
    Operation::Jump | Operation::ForPrepare(_) => Exit::Jump(jump_target(code, pc)?),
    Operation::Test(_) | Operation::TestSet(_) | Operation::IteratorStep { .. } => Exit::Branch {
      taken: end,
      skipped: end + 1,
    },
    Operation::ForStep(_) => Exit::Branch {
      taken: jump_target(code, pc)?,
      skipped: end,
    },
    Operation::TailCall { .. } => Exit::TailCall { resume: end },
    Operation::Return(_) => Exit::Return,
    _ => Exit::Next,
  };
  Some((operation, exit))
}
