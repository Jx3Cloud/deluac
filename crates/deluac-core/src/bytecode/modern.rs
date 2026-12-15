//! The seven-bit instruction formats. Keep the original operands (including
//! the k bit) for listings and reference comparison. Normalization folds
//! multi-word operations only after identifying their payloads.
use super::opcode::{Argument, WireInstruction};
use crate::func::{Function, LuaVersion};
use crate::{Error, Result};

#[derive(Clone, Copy)]
enum Field {
  Reg,
  Up,
  Const,
  Rk,
  Imm,
  Signed,
  Unused,
}
use Field::*;

#[derive(Clone, Copy)]
enum Format {
  Abc(Field, Field, Field),
  Literal,
  Constant,
  Child,
  Jump,
  Forward,
  Back,
  GlobalCheck,
  Extra,
}

macro_rules! opcodes {
  ($($variant:ident $name:literal $format:expr;)+) => {
    #[derive(Debug,Clone,Copy,PartialEq,Eq)]
    pub enum Opcode { $($variant),+ }

    impl Opcode {
      fn decode(version:LuaVersion, number:usize) -> Option<Self> {
        // The immediate shifts trade places in 5.5. Two new instructions
        // precede VARARGPREP at the end of the opcode space.
        const OPCODES:&[Opcode] = &[$(Opcode::$variant),+];
        let index = match (version,number) {
          (LuaVersion::Lua54, 32 | 33) => number ^ 1,
          (LuaVersion::Lua54, 81..) => number+2,
          _ => number,
        };
        OPCODES.get(index).copied()
      }

      pub fn mnemonic(self) -> &'static str {
        match self {$(Self::$variant => $name),+}
      }

      fn format(self) -> Format {
        match self {$(Self::$variant => $format),+}
      }
    }
  };
}

use Format::Abc;
// Order follows Lua 5.5. The B and C fields of NEWTABLE and SETLIST
// are unpacked using the version-specific split before interpretation.
#[rustfmt::skip]
opcodes! {
  Move       "MOVE"       Abc(Reg,Reg,Unused);
  LoadI      "LOADI"      Format::Literal;
  LoadF      "LOADF"      Format::Literal;
  LoadK      "LOADK"      Format::Constant;
  LoadKx     "LOADKX"     Abc(Reg,Unused,Unused);
  LoadFalse  "LOADFALSE"  Abc(Reg,Unused,Unused);
  FalseSkip  "LFALSESKIP" Abc(Reg,Unused,Unused);
  LoadTrue   "LOADTRUE"   Abc(Reg,Unused,Unused);
  LoadNil    "LOADNIL"    Abc(Reg,Imm,Unused);
  GetUpval   "GETUPVAL"   Abc(Reg,Up,Unused);
  SetUpval   "SETUPVAL"   Abc(Reg,Up,Unused);
  GetTabUp   "GETTABUP"   Abc(Reg,Up,Const);
  GetTable   "GETTABLE"   Abc(Reg,Reg,Reg);
  GetI       "GETI"       Abc(Reg,Reg,Imm);
  GetField   "GETFIELD"   Abc(Reg,Reg,Const);
  SetTabUp   "SETTABUP"   Abc(Up,Const,Rk);
  SetTable   "SETTABLE"   Abc(Reg,Reg,Rk);
  SetI       "SETI"       Abc(Reg,Imm,Rk);
  SetField   "SETFIELD"   Abc(Reg,Const,Rk);
  NewTable   "NEWTABLE"   Abc(Reg,Imm,Imm);
  Method     "SELF"       Abc(Reg,Reg,Rk);
  AddI       "ADDI"       Abc(Reg,Reg,Signed);
  AddK       "ADDK"       Abc(Reg,Reg,Const);
  SubK       "SUBK"       Abc(Reg,Reg,Const);
  MulK       "MULK"       Abc(Reg,Reg,Const);
  ModK       "MODK"       Abc(Reg,Reg,Const);
  PowK       "POWK"       Abc(Reg,Reg,Const);
  DivK       "DIVK"       Abc(Reg,Reg,Const);
  IDivK      "IDIVK"      Abc(Reg,Reg,Const);
  BandK      "BANDK"      Abc(Reg,Reg,Const);
  BorK       "BORK"       Abc(Reg,Reg,Const);
  BxorK      "BXORK"      Abc(Reg,Reg,Const);
  ShlI       "SHLI"       Abc(Reg,Reg,Signed);
  ShrI       "SHRI"       Abc(Reg,Reg,Signed);
  Add        "ADD"        Abc(Reg,Reg,Reg);
  Sub        "SUB"        Abc(Reg,Reg,Reg);
  Mul        "MUL"        Abc(Reg,Reg,Reg);
  Mod        "MOD"        Abc(Reg,Reg,Reg);
  Pow        "POW"        Abc(Reg,Reg,Reg);
  Div        "DIV"        Abc(Reg,Reg,Reg);
  IDiv       "IDIV"       Abc(Reg,Reg,Reg);
  Band       "BAND"       Abc(Reg,Reg,Reg);
  Bor        "BOR"        Abc(Reg,Reg,Reg);
  Bxor       "BXOR"       Abc(Reg,Reg,Reg);
  Shl        "SHL"        Abc(Reg,Reg,Reg);
  Shr        "SHR"        Abc(Reg,Reg,Reg);
  MmBin      "MMBIN"      Abc(Reg,Reg,Imm);
  MmBinI     "MMBINI"     Abc(Reg,Signed,Imm);
  MmBinK     "MMBINK"     Abc(Reg,Const,Imm);
  Unm        "UNM"        Abc(Reg,Reg,Unused);
  Bnot       "BNOT"       Abc(Reg,Reg,Unused);
  Not        "NOT"        Abc(Reg,Reg,Unused);
  Len        "LEN"        Abc(Reg,Reg,Unused);
  Concat     "CONCAT"     Abc(Reg,Imm,Unused);
  Close      "CLOSE"      Abc(Reg,Unused,Unused);
  Tbc        "TBC"        Abc(Reg,Unused,Unused);
  Jmp        "JMP"        Format::Jump;
  Eq         "EQ"         Abc(Reg,Reg,Unused);
  Lt         "LT"         Abc(Reg,Reg,Unused);
  Le         "LE"         Abc(Reg,Reg,Unused);
  EqK        "EQK"        Abc(Reg,Const,Unused);
  EqI        "EQI"        Abc(Reg,Signed,Imm);
  LtI        "LTI"        Abc(Reg,Signed,Imm);
  LeI        "LEI"        Abc(Reg,Signed,Imm);
  GtI        "GTI"        Abc(Reg,Signed,Imm);
  GeI        "GEI"        Abc(Reg,Signed,Imm);
  Test       "TEST"       Abc(Reg,Unused,Unused);
  TestSet    "TESTSET"    Abc(Reg,Reg,Unused);
  Call       "CALL"       Abc(Reg,Imm,Imm);
  TailCall   "TAILCALL"   Abc(Reg,Imm,Imm);
  Return     "RETURN"     Abc(Reg,Imm,Imm);
  Return0    "RETURN0"    Abc(Unused,Unused,Unused);
  Return1    "RETURN1"    Abc(Reg,Unused,Unused);
  ForLoop    "FORLOOP"    Format::Back;
  ForPrep    "FORPREP"    Format::Forward;
  TForPrep   "TFORPREP"   Format::Forward;
  TForCall   "TFORCALL"   Abc(Reg,Unused,Imm);
  TForLoop   "TFORLOOP"   Format::Back;
  SetList    "SETLIST"    Abc(Reg,Imm,Imm);
  Closure    "CLOSURE"    Format::Child;
  Vararg     "VARARG"     Abc(Reg,Reg,Imm);
  GetVarg    "GETVARG"    Abc(Reg,Reg,Reg);
  ErrNNil    "ERRNNIL"    Format::GlobalCheck;
  VarargPrep "VARARGPREP" Abc(Imm,Unused,Unused);
  ExtraArg   "EXTRAARG"   Format::Extra;
}

#[derive(Clone, Copy, Debug)]
pub struct Instruction {
  pub op: Opcode,
  pub a: usize,
  pub b: usize,
  pub c: usize,
  pub k: bool,
  pub ax: usize,
}

impl Instruction {
  pub fn bx(self) -> usize {
    self.ax >> 8
  }
  pub fn literal(self) -> isize {
    self.bx() as isize - 65535
  }
  pub fn jump(self) -> isize {
    self.ax as isize - 16777215
  }

  fn has_extra(self) -> bool {
    matches!(self.op, Opcode::LoadKx | Opcode::NewTable) || self.op == Opcode::SetList && self.k
  }

  fn arguments(self, version: LuaVersion, load_index: bool) -> [Argument; 4] {
    use Argument::{Constant, Immediate, Offset, Prototype, Register, Upvalue};
    let unused = Argument::Unused(0);
    let register = Register(self.a);
    let bx = self.bx();
    let arg = |field, value| match field {
      Reg => Register(value),
      Up => Upvalue(value),
      Const => Constant(value),
      Rk if self.k || self.op == Opcode::Method && version == LuaVersion::Lua55 => Constant(value),
      Rk => Register(value),
      Imm => Immediate(value),
      Signed => Argument::Signed(value as isize - 127),
      Unused => Argument::Unused(value),
    };
    match self.op.format() {
      Abc(a, b, c) => {
        let b = if self.op == Opcode::Vararg && version == LuaVersion::Lua54 {
          Unused
        } else {
          b
        };
        [
          arg(a, self.a),
          arg(b, self.b),
          arg(c, self.c),
          Argument::Flag(self.k),
        ]
      }
      Format::Literal => [register, Argument::Signed(self.literal()), unused, unused],
      Format::Constant => [register, Constant(bx), unused, unused],
      Format::Child => [register, Prototype(bx), unused, unused],
      Format::Jump => [Offset(self.jump()), unused, unused, unused],
      Format::Forward => [
        register,
        Offset(bx as isize + isize::from(self.op == Opcode::ForPrep)),
        unused,
        unused,
      ],
      Format::Back => [register, Offset(-(bx as isize)), unused, unused],
      Format::GlobalCheck => [
        register,
        if bx == 0 { unused } else { Constant(bx - 1) },
        unused,
        unused,
      ],
      Format::Extra => [
        if load_index {
          Constant(self.ax)
        } else {
          Immediate(self.ax)
        },
        unused,
        unused,
        unused,
      ],
    }
  }
}

pub fn decode(f: &Function) -> Result<Vec<Instruction>> {
  f.version().require_enabled()?;
  if !matches!(f.version(), LuaVersion::Lua54 | LuaVersion::Lua55) {
    return Err(Error::ExpectedModernOpcode);
  }
  let mut words = Vec::with_capacity(f.code.len());
  let mut payload = false;
  for (pc, &raw) in f.code.iter().enumerate() {
    let word = raw as usize;
    let n = word & 127;
    let op = Opcode::decode(f.version(), n).ok_or(Error::UnknownOpcode {
      version: f.version(),
      opcode: n,
      pc,
    })?;
    if payload {
      if op != Opcode::ExtraArg {
        return Err(Error::ExpectedExtraArg { pc });
      }
    } else if op == Opcode::ExtraArg {
      return Err(Error::UnexpectedExtraArg { pc });
    }
    let split =
      if f.version() == LuaVersion::Lua55 && matches!(op, Opcode::NewTable | Opcode::SetList) {
        6
      } else {
        8
      };
    let decoded = Instruction {
      op,
      a: (word >> 7) & 255,
      b: (word >> 16) & ((1 << split) - 1),
      c: word >> (16 + split),
      k: word & (1 << 15) != 0,
      ax: word >> 7,
    };
    payload = decoded.has_extra();
    words.push(decoded);
  }
  if payload {
    return Err(Error::MissingExtraArg);
  }
  Ok(words)
}

pub(super) fn describe(f: &Function) -> Result<Vec<WireInstruction>> {
  let mut load_index = false;
  Ok(
    decode(f)?
      .into_iter()
      .map(|ins| {
        let arguments = ins.arguments(f.version(), load_index);
        load_index = ins.op == Opcode::LoadKx;
        WireInstruction {
          opcode: crate::Opcode::Modern(ins.op),
          arguments,
        }
      })
      .collect(),
  )
}
