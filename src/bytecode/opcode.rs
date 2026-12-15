//! Instruction formats for the Lua 5.1, 5.2 and 5.3 chunk readers.
//! Only this module interprets the low six bits as an opcode number.
use crate::func::{Constant, Function, LuaVersion};
use anyhow::{ensure, Context, Result};
use Field::*;
use Format::*;

#[derive(Clone, Copy)]
enum Field {
  Reg,
  Rk,
  Up,
  Imm,
  Skip,
}

enum Format {
  Abc(Field, Field, Field),
  RegisterConstant,
  Child,
  Jump,
  CloseJump,
  NilRange,
  Extra,
  ConstantIndex,
}

// Each column is a wire encoding. Build the lookup tables at compile time
// so an accidental duplicate number cannot silently change the decoder.
macro_rules! opcodes {
  (@insert $table:ident, $op:expr, -) => {};
  (@insert $table:ident, $op:expr, $index:literal) => {
    assert!($table[$index].is_none());
    $table[$index] = Some($op);
  };
  (
    $($op:ident $name:literal [$lua51:tt, $lua52:tt, $lua53:tt] $format:expr;)+
    @arithmetic {
      $($math:ident $mnemonic:literal [$a51:tt, $a52:tt, $a53:tt] $symbol:literal;)+
    }
  ) => {
    // Shared analysis handles every operation even when a build omits its producer.
    #[cfg_attr(not(any(feature = "lua54", feature = "lua55")), allow(dead_code))]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Op {
      $($op,)+
      Arithmetic(Arithmetic),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Arithmetic { $($math,)+ }

    impl Arithmetic {
      pub fn symbol(self) -> &'static str {
        match self { $(Self::$math => $symbol,)+ }
      }

      pub fn opcode(symbol: &str) -> Option<Op> {
        match symbol {
          $($symbol => Some(Op::Arithmetic(Self::$math)),)+
          _ => None,
        }
      }
    }

    impl Op {
      pub fn mnemonic(self) -> &'static str {
        match self {
          $(Self::$op => $name,)+
          $(Self::Arithmetic(Arithmetic::$math) => $mnemonic,)+
        }
      }

      fn format(self) -> Format {
        match self {
          $(Self::$op => $format,)+
          Self::Arithmetic(_) => Abc(Reg, Rk, Rk),
        }
      }

      const fn table(version: LuaVersion) -> [Option<Self>; 64] {
        let mut ops = [None; 64];
        match version {
          LuaVersion::Lua51 => {
            $(opcodes!(@insert ops, Self::$op, $lua51);)+
            $(opcodes!(@insert ops, Self::Arithmetic(Arithmetic::$math), $a51);)+
          }
          LuaVersion::Lua52 => {
            $(opcodes!(@insert ops, Self::$op, $lua52);)+
            $(opcodes!(@insert ops, Self::Arithmetic(Arithmetic::$math), $a52);)+
          }
          LuaVersion::Lua53 => {
            $(opcodes!(@insert ops, Self::$op, $lua53);)+
            $(opcodes!(@insert ops, Self::Arithmetic(Arithmetic::$math), $a53);)+
          }
          LuaVersion::Lua54 | LuaVersion::Lua55 => panic!("expected a six-bit opcode"),
        }
        ops
      }
    }
  }
}

#[rustfmt::skip]
opcodes! {
  // Operation   Mnemonic      5.1 5.2 5.3   Operand format
  Move          "MOVE"       [ 0,  0,  0] Abc(Reg, Reg, Skip);
  LoadK         "LOADK"      [ 1,  1,  1] RegisterConstant;
  LoadKx        "LOADKX"     [ -,  2,  2] Abc(Reg, Skip, Skip);
  LoadBool      "LOADBOOL"   [ 2,  3,  3] Abc(Reg, Imm, Imm);
  LoadNil       "LOADNIL"    [ 3,  -,  -] Abc(Reg, Reg, Skip);
  LoadNilCount  "LOADNIL"    [ -,  4,  4] NilRange;
  GetUpval      "GETUPVAL"   [ 4,  5,  5] Abc(Reg, Up, Skip);
  GetGlobal     "GETGLOBAL"  [ 5,  -,  -] RegisterConstant;
  GetTabUp      "GETTABUP"   [ -,  6,  6] Abc(Reg, Up, Rk);
  GetTable      "GETTABLE"   [ 6,  7,  7] Abc(Reg, Reg, Rk);
  SetGlobal     "SETGLOBAL"  [ 7,  -,  -] RegisterConstant;
  SetTabUp      "SETTABUP"   [ -,  8,  8] Abc(Up, Rk, Rk);
  SetUpval      "SETUPVAL"   [ 8,  9,  9] Abc(Reg, Up, Skip);
  SetTable      "SETTABLE"   [ 9, 10, 10] Abc(Reg, Rk, Rk);
  NewTable      "NEWTABLE"   [10, 11, 11] Abc(Reg, Imm, Imm);
  Method        "SELF"       [11, 12, 12] Abc(Reg, Reg, Rk);
  Bnot          "BNOT"       [ -,  -, 26] Abc(Reg, Reg, Skip);
  Unm           "UNM"        [18, 19, 25] Abc(Reg, Reg, Skip);
  Not           "NOT"        [19, 20, 27] Abc(Reg, Reg, Skip);
  Len           "LEN"        [20, 21, 28] Abc(Reg, Reg, Skip);
  Concat        "CONCAT"     [21, 22, 29] Abc(Reg, Reg, Reg);
  Jmp           "JMP"        [22,  -,  -] Jump;
  JmpClose      "JMP"        [ -, 23, 30] CloseJump;
  Eq            "EQ"         [23, 24, 31] Abc(Imm, Rk, Rk);
  Lt            "LT"         [24, 25, 32] Abc(Imm, Rk, Rk);
  Le            "LE"         [25, 26, 33] Abc(Imm, Rk, Rk);
  Test          "TEST"       [26, 27, 34] Abc(Reg, Skip, Imm);
  TestSet       "TESTSET"    [27, 28, 35] Abc(Reg, Reg, Imm);
  Call          "CALL"       [28, 29, 36] Abc(Reg, Imm, Imm);
  TailCall      "TAILCALL"   [29, 30, 37] Abc(Reg, Imm, Imm);
  Return        "RETURN"     [30, 31, 38] Abc(Reg, Imm, Skip);
  ForLoop       "FORLOOP"    [31, 32, 39] Jump;
  ForPrep       "FORPREP"    [32, 33, 40] Jump;
  TForLoop      "TFORLOOP"   [33,  -,  -] Abc(Reg, Skip, Imm);
  TForCall      "TFORCALL"   [ -, 34, 41] Abc(Reg, Skip, Imm);
  TForJump      "TFORLOOP"   [ -, 35, 42] Jump;
  SetList       "SETLIST"    [34, 36, 43] Abc(Reg, Imm, Imm);
  Close         "CLOSE"      [35,  -,  -] Abc(Reg, Skip, Skip);
  Closure       "CLOSURE"    [36, 37, 44] Child;
  Vararg        "VARARG"     [37, 38, 45] Abc(Reg, Imm, Skip);
  ExtraArg      "EXTRAARG"   [ -, 39, 46] Extra;
  ExtraConstant "EXTRAARG"   [ -,  -,  -] ConstantIndex;
  Tbc           "TBC"         [ -,  -,  -] Abc(Reg, Skip, Skip);
  CheckGlobal   "ERRNNIL"     [ -,  -,  -] Abc(Reg, Imm, Skip);
  Block         "BLOCK"      [ -,  -,  -] Extra;

  @arithmetic {
    Add          "ADD"        [12, 13, 13] "+";
    Subtract     "SUB"        [13, 14, 14] "-";
    Multiply     "MUL"        [14, 15, 15] "*";
    Divide       "DIV"        [15, 16, 18] "/";
    Modulo       "MOD"        [16, 17, 16] "%";
    Power        "POW"        [17, 18, 17] "^";
    FloorDivide  "IDIV"       [ -,  -, 19] "//";
    BitAnd       "BAND"       [ -,  -, 20] "&";
    BitOr        "BOR"        [ -,  -, 21] "|";
    BitXor       "BXOR"       [ -,  -, 22] "~";
    ShiftLeft    "SHL"        [ -,  -, 23] "<<";
    ShiftRight   "SHR"        [ -,  -, 24] ">>";
  }
}

impl Op {
  /// A scalar operator that writes A, including concatenation.
  pub fn is_operator(self) -> bool {
    matches!(
      self,
      Self::Arithmetic(_) | Self::Unm | Self::Not | Self::Len | Self::Concat | Self::Bnot
    )
  }

  /// A local, upvalue, global, or register-based table/method lookup.
  /// GETTABUP reads a table binding directly and can have different timing.
  pub fn is_plain_lookup(self) -> bool {
    matches!(
      self,
      Self::Move | Self::GetUpval | Self::GetGlobal | Self::GetTable | Self::Method
    )
  }

  /// Loads recognizable without reading a second word or a table upvalue.
  pub fn is_plain_load(self) -> bool {
    self.is_plain_lookup() || matches!(self, Self::LoadK | Self::LoadBool | Self::LoadNil)
  }

  pub fn is_comparison(self) -> bool {
    matches!(self, Self::Eq | Self::Lt | Self::Le)
  }

  pub fn is_plain_test(self) -> bool {
    self.is_comparison() || self == Self::Test
  }

  pub fn is_test(self) -> bool {
    self.is_plain_test() || self == Self::TestSet
  }

  // Instructions that can start a value after a conditional close.
  #[cfg(any(
    feature = "lua52",
    feature = "lua53",
    feature = "lua54",
    feature = "lua55"
  ))]
  pub(super) fn starts_value(self) -> bool {
    self.is_plain_load()
      || self.is_operator()
      || matches!(
        self,
        Self::LoadKx
          | Self::LoadNilCount
          | Self::GetTabUp
          | Self::NewTable
          | Self::Closure
          | Self::Vararg
      )
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operand {
  Register(usize),
  Constant(usize),
}

impl Operand {
  /// Exclusive upper bound on constant indices in an RK operand.
  pub const RK_LIMIT: usize = 1 << 8;

  // SELF takes a constant index in its RK window. Lua 5.5 also
  // requires a separate key register for long method names.
  pub(crate) fn method_key_in_register(constants: &[Constant], index: usize) -> bool {
    match constants.get(index) {
      Some(Constant::String(_)) => index >= Self::RK_LIMIT,
      Some(Constant::LongString(_)) => true,
      _ => false,
    }
  }

  pub(crate) fn decode(encoded: usize) -> Self {
    match encoded.checked_sub(Self::RK_LIMIT) {
      Some(index) => Self::Constant(index),
      None => Self::Register(encoded),
    }
  }

  // Bytecode layout recognizers still compare nearby encoded operands.
  pub fn encoded(self) -> usize {
    match self {
      Self::Register(register) => register,
      Self::Constant(index) => Self::RK_LIMIT + index,
    }
  }

  pub fn constant(self) -> Option<usize> {
    match self {
      Self::Constant(index) => Some(index),
      Self::Register(_) => None,
    }
  }
}

// Even unused fields participate in exact reference comparisons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(feature = "lua54", feature = "lua55")), allow(dead_code))]
pub(crate) enum Argument {
  Register(usize),
  Constant(usize),
  Upvalue(usize),
  Immediate(usize),
  Signed(isize),
  Flag(bool),
  Unused(usize),
  Prototype(usize),
  Offset(isize),
  CloseFrom(usize),
}

impl Field {
  fn argument(self, value: usize) -> Argument {
    match self {
      Reg => Argument::Register(value),
      Rk => match Operand::decode(value) {
        Operand::Register(r) => Argument::Register(r),
        Operand::Constant(k) => Argument::Constant(k),
      },
      Up => Argument::Upvalue(value),
      Imm => Argument::Immediate(value),
      Skip => Argument::Unused(value),
    }
  }
}

pub(crate) const JUMP_BIAS: isize = 131_071;

/// Facts from the original instructions that normalized operands do not encode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(any(feature = "lua54", feature = "lua55")), allow(dead_code))]
pub(crate) enum WordOrigin {
  #[default]
  Ordinary,
  /// Lua 5.5 reserves a CLOSE after a goto or break, even when no
  /// upvalues are open. Structured jumps do not have this placeholder.
  ReservedClose,
  /// Lua 5.2/5.3 encoded the close on the transfer. Normalization
  /// either emitted a preceding CLOSE or shared one at its destination.
  ClosingJump { shared: bool },
  /// A repeat back edge identified before normalizing its closing jumps.
  RepeatRestart,
  /// The paired exit synthesized when separating the two repeat closes.
  RepeatExit,
  /// TFORPREP installs the fourth iterator result as a closing value.
  PrepareIterator(u8),
  /// GETUPVAL used this register before GETTABLE. Redirecting a computed
  /// key or result can hide whether the receiver reused the destination.
  UpvalueReceiver(u8),
}

/// Normalized operands can exceed the original RK window. An immediate
/// literal can still be used after a large constant pool has been built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Word {
  pub op: Op,
  pub origin: WordOrigin,
  a: u8,
  b: u32,
  c: u32,
}

pub(crate) type Fields = (Op, usize, usize, usize, usize);

pub(crate) fn fields(word: Word) -> Fields {
  let (b, c) = (word.b as usize, word.c as usize);
  (word.op, word.a as usize, b, c, (b << 9) | c)
}

impl Word {
  pub(crate) fn abc(op: Op, a: usize, b: usize, c: usize) -> Self {
    debug_assert!(a < 256 && b <= u32::MAX as usize && c <= u32::MAX as usize);
    Self {
      op,
      origin: WordOrigin::Ordinary,
      a: a as u8,
      b: b as u32,
      c: c as u32,
    }
  }

  #[cfg(any(feature = "lua54", feature = "lua55"))]
  pub(super) fn with_origin(mut self, origin: WordOrigin) -> Self {
    self.origin = origin;
    self
  }

  pub(crate) fn upvalue_receiver(self) -> Option<usize> {
    match self.origin {
      WordOrigin::UpvalueReceiver(slot) => Some(slot as usize),
      _ => None,
    }
  }

  pub(super) fn abx(op: Op, a: usize, bx: usize) -> Self {
    Self::abc(op, a, bx >> 9, bx & 511)
  }

  fn from_data(op: Op, data: u32) -> Self {
    Self::abx(op, (data & 255) as usize, (data >> 8) as usize)
  }

  #[cfg(any(
    feature = "lua52",
    feature = "lua53",
    feature = "lua54",
    feature = "lua55"
  ))]
  pub(super) fn set_bx(&mut self, bx: usize) {
    self.b = (bx >> 9) as u32;
    self.c = (bx & 511) as u32;
  }

  /// The next word supplies the constant index or table batch number.
  pub(super) fn has_extra(self) -> bool {
    self.op == Op::LoadKx || self.op == Op::SetList && fields(self).3 == 0
  }

  pub fn extra(self) -> Option<usize> {
    matches!(self.op, Op::Block | Op::ExtraArg | Op::ExtraConstant)
      .then(|| self.a as usize | (fields(self).4 << 8))
  }

  pub fn arguments(self) -> [Argument; 3] {
    use Argument::*;
    let (op, a, b, c, bx) = fields(self);
    let offset = Offset(jump_distance(bx));
    match op.format() {
      Abc(x, y, z) => [x.argument(a), y.argument(b), z.argument(c)],
      RegisterConstant => [Register(a), Constant(bx), Unused(0)],
      Child => [Register(a), Prototype(bx), Unused(0)],
      Jump => [Register(a), offset, Unused(0)],
      CloseJump if a == 0 => [Register(a), offset, Unused(0)],
      CloseJump => [CloseFrom(a - 1), offset, Unused(0)],
      NilRange => [Register(a), Register(a + b), Unused(c)],
      ConstantIndex => [Constant(a | bx << 8), Unused(0), Unused(0)],
      Extra => [Immediate(a | bx << 8), Unused(0), Unused(0)],
    }
  }
}

pub(crate) fn jump_distance(bx: usize) -> isize {
  // The normalized field also accommodates long backward jumps from
  // seven-bit instruction formats, whose biased offset can be negative.
  bx as i32 as isize - JUMP_BIAS
}

pub(crate) fn jump_target(code: &[Word], pc: usize) -> Option<usize> {
  let (_, _, _, _, bx) = fields(*code.get(pc)?);
  (pc + 1).checked_add_signed(jump_distance(bx))
}

pub(crate) struct WireInstruction {
  pub name: &'static str,
  pub arguments: [Argument; 4],
}

/// Listings and reference comparisons must use original PCs, before
/// expanding closure bindings or folding multi-word operations.
pub(crate) fn wire_instructions(f: &Function) -> Result<Vec<WireInstruction>> {
  #[cfg(any(feature = "lua54", feature = "lua55"))]
  if matches!(f.version(), LuaVersion::Lua54 | LuaVersion::Lua55) {
    f.version().require_enabled()?;
    return super::modern::describe(f);
  }
  Ok(
    decode_words(f)?
      .into_iter()
      .map(|word| {
        let [a, b, c] = word.arguments();
        WireInstruction {
          name: word.op.mnemonic(),
          arguments: [a, b, c, Argument::Unused(0)],
        }
      })
      .collect(),
  )
}

pub(crate) fn decode_words(f: &Function) -> Result<Vec<Word>> {
  const LUA51: [Option<Op>; 64] = Op::table(LuaVersion::Lua51);
  const LUA52: [Option<Op>; 64] = Op::table(LuaVersion::Lua52);
  const LUA53: [Option<Op>; 64] = Op::table(LuaVersion::Lua53);
  let table = match f.version() {
    LuaVersion::Lua51 if cfg!(feature = "lua51") => &LUA51,
    LuaVersion::Lua52 if cfg!(feature = "lua52") => &LUA52,
    LuaVersion::Lua53 if cfg!(feature = "lua53") => &LUA53,
    version => {
      version.require_enabled()?;
      anyhow::bail!("expected a six-bit opcode");
    }
  };
  let decode = |pc, raw: u32| -> Result<Word> {
    let number = (raw & 63) as usize;
    let op = table[number]
      .with_context(|| format!("unexpected Lua {} opcode {number} at {pc}", f.version()))?;
    Ok(Word::from_data(op, raw >> 6))
  };
  let mut words = Vec::with_capacity(f.code.len());
  let mut input = f.code.iter().copied().enumerate();
  while let Some((pc, raw)) = input.next() {
    let word = decode(pc, raw)?;
    ensure!(word.op != Op::ExtraArg, "unexpected EXTRAARG at {pc}");
    words.push(word);
    if !word.has_extra() {
      continue;
    }
    // In 5.1 an extended list offset occupies all 32 bits. In later
    // formats the producer determines whether Ax is an index or a count.
    if f.version() == LuaVersion::Lua51 {
      let (_, data) = input.next().context("missing SETLIST block")?;
      words.push(Word::from_data(Op::Block, data));
    } else {
      let (pc, raw) = input.next().context("missing EXTRAARG")?;
      let mut payload = decode(pc, raw)?;
      ensure!(payload.op == Op::ExtraArg, "expected EXTRAARG at {pc}");
      if word.op == Op::LoadKx {
        payload.op = Op::ExtraConstant;
      }
      words.push(payload);
    }
  }
  Ok(words)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn opcode_tables_cover_each_instruction_set() {
    use LuaVersion::*;
    for (dialect, count, nineteen) in [
      (Lua51, 38, Op::Not),
      (Lua52, 40, Op::Unm),
      (Lua53, 47, Op::Arithmetic(Arithmetic::FloorDivide)),
    ] {
      let ops = Op::table(dialect);
      assert!(ops[..count].iter().all(Option::is_some));
      assert!(ops[count..].iter().all(Option::is_none));
      assert_eq!(ops[19], Some(nineteen));
      for &op in ops.iter().flatten() {
        if let Op::Arithmetic(operator) = op {
          assert_eq!(Arithmetic::opcode(operator.symbol()), Some(op));
        }
      }
    }
    assert_eq!(Op::table(Lua51)[33], Some(Op::TForLoop));
    assert_eq!(Op::table(Lua52)[35], Some(Op::TForJump));
    assert_eq!(Op::table(Lua53)[30], Some(Op::JmpClose));
  }

  #[test]
  fn operand_roles_distinguish_ranges_indices_and_unused_fields() {
    use Argument::*;
    let args = |op, a, b, c| Word::abc(op, a, b, c).arguments();
    assert_eq!(
      args(Op::LoadNil, 3, 5, 1),
      [Register(3), Register(5), Unused(1)]
    );
    assert_eq!(
      args(Op::LoadNilCount, 3, 5, 1),
      [Register(3), Register(8), Unused(1)]
    );
    assert_eq!(
      args(Op::SetTabUp, 1, 255, 256),
      [Upvalue(1), Register(255), Constant(0)]
    );
    assert_eq!(
      args(Op::GetTabUp, 2, 0, 511),
      [Register(2), Upvalue(0), Constant(255)]
    );
    assert_eq!(
      args(Op::LoadK, 2, 1, 3),
      [Register(2), Constant(515), Unused(0)]
    );
    assert_eq!(
      args(Op::JmpClose, 2, 255, 510),
      [CloseFrom(1), Offset(-1), Unused(0)]
    );
  }
}
