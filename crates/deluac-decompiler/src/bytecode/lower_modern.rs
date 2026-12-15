//! Convert the Lua 5.4 and 5.5 instruction sets into the operations shared
//! by the control-flow and source passes. None of these rewrites touch the
//! original prototype, which retains its exact constant and instruction order.
mod control;

use super::modern::{decode, Instruction, Opcode::*};
use super::relocate::{emit_bindings, patch_jump};
use super::{Arithmetic, Op, Operand, Word};
use crate::dialect::SourceDialect;
use crate::func::{Constant, Function, LuaVersion};
use crate::{Error, Result};
use std::borrow::Cow;
use std::collections::HashMap;

fn constant(index: usize) -> usize {
  Operand::RK_LIMIT + index
}

// An immediate and a reference to a constant with the same value have
// different effects on the compiler's pool. Give immediates their own
// identities, beyond the original pool, during analysis only.
struct Immediates<'a, 'f> {
  constants: &'a mut Cow<'f, [Constant]>,
  slots: HashMap<(isize, bool), usize>,
  number: u8,
}

impl Immediates<'_, '_> {
  fn slot(&mut self, value: isize, float: bool) -> usize {
    *self.slots.entry((value, float)).or_insert_with(|| {
      let slot = self.constants.len();
      self.constants.to_mut().push(if !float {
        Constant::Integer(value as i64)
      } else if self.number == 4 {
        Constant::Number((value as f32).to_bits().into())
      } else {
        Constant::Number((value as f64).to_bits())
      });
      slot
    })
  }
}

// The slow path records the original operator and operand order. In
// particular x - 3 and x + (-3) have the same fast path, as do x << 3
// and x >> (-3). Validate both paths before collapsing them.
fn binary(
  pc: usize,
  ins: Instruction,
  mm: Instruction,
  literals: &mut Immediates<'_, '_>,
) -> Result<Word> {
  use Arithmetic as A;
  let (event, operator) = match ins.op {
    AddI if mm.c == 7 => (7, A::Subtract),
    AddI | Add | AddK => (6, A::Add),
    Sub | SubK => (7, A::Subtract),
    Mul | MulK => (8, A::Multiply),
    Mod | ModK => (9, A::Modulo),
    Pow | PowK => (10, A::Power),
    Div | DivK => (11, A::Divide),
    IDiv | IDivK => (12, A::FloorDivide),
    Band | BandK => (13, A::BitAnd),
    Bor | BorK => (14, A::BitOr),
    Bxor | BxorK => (15, A::BitXor),
    ShrI if mm.c == 16 => (16, A::ShiftLeft),
    ShlI | Shl => (16, A::ShiftLeft),
    ShrI | Shr => (17, A::ShiftRight),
    _ => return Err(Error::ExpectedBinaryOperator { pc }),
  };
  if mm.a != ins.b || mm.c != event {
    return Err(Error::InconsistentMetamethod { pc });
  }
  let right = match ins.op {
    AddI | ShlI | ShrI => {
      let negate = matches!((ins.op, mm.c), (AddI, 7) | (ShrI, 16));
      let immediate = mm.b as isize - 127;
      if mm.op != MmBinI || ins.c as isize - 127 != if negate { -immediate } else { immediate } {
        return Err(Error::InconsistentImmediateOperand { pc });
      }
      constant(literals.slot(immediate, false))
    }
    AddK | SubK | MulK | ModK | PowK | DivK | IDivK | BandK | BorK | BxorK => {
      if mm.op != MmBinK || mm.b != ins.c {
        return Err(Error::InconsistentConstantOperand { pc });
      }
      constant(mm.b)
    }
    _ => {
      if mm.op != MmBin || mm.b != ins.c || mm.k {
        return Err(Error::InconsistentRegisterOperand { pc });
      }
      mm.b
    }
  };
  let (left, right) = if mm.k { (right, mm.a) } else { (mm.a, right) };
  Ok(Word::abc(Op::Arithmetic(operator), ins.a, left, right))
}

pub(super) fn normalize(
  f: &Function,
  language: SourceDialect,
  environment: Option<usize>,
  number: u8,
  constants: &mut Cow<'_, [Constant]>,
) -> Result<(Vec<Word>, Vec<Option<usize>>)> {
  let words = decode(f)?;
  let lua55 = f.version() == LuaVersion::Lua55;
  let flow = control::ControlFlow::analyze(&words, lua55);
  let mut literals = Immediates {
    constants,
    slots: HashMap::new(),
    number,
  };
  let mut starts = vec![None; words.len() + 1];
  let mut jumps = Vec::new();
  let mut code = Vec::with_capacity(words.len());
  let global = |up, key: usize| {
    Some(up) == environment
      && f
        .constants
        .get(key)
        .and_then(Constant::as_string)
        .and_then(|name| language.global_identifier(name))
        .is_some()
  };
  let mut pc = 0;
  while let Some(&ins) = words.get(pc) {
    starts[pc] = Some(code.len());
    let Instruction { op, a, b, c, k, .. } = ins;
    let bx = ins.bx();
    let value = if k { constant(c) } else { c };
    let abc = Word::abc;
    let simple = |op| abc(op, a, b, 0);
    if flow.repeat_close(pc) {
      let close = abc(Op::Close, words[pc + 1].a, 0, 0);
      starts[pc + 3] = Some(code.len());
      code.push(close);
      jumps.push((code.len(), pc + 4));
      let mut exit = abc(Op::Jmp, 0, 0, 0);
      exit.origin = super::WordOrigin::RepeatExit;
      code.push(exit);
      starts[pc + 1] = Some(code.len());
      code.push(close);
      starts[pc + 2] = Some(code.len());
      let restart = (pc + 3)
        .checked_add_signed(words[pc + 2].jump())
        .ok_or(Error::InvalidRepeatEdge { pc: pc + 2 })?;
      jumps.push((code.len(), restart));
      let mut back = abc(Op::Jmp, 0, 0, 0);
      back.origin = super::WordOrigin::RepeatRestart;
      code.push(back);
      pc += 4;
      continue;
    }
    let result = match op {
      // Lua 5.5 cannot encode a long or high-index method name in
      // SELF. It leaves the key above the call frame, copies the
      // receiver and indexes it. The second word must have no other
      // predecessor, and neither destination can overlap the key.
      Move
        if lua55
          && a > b
          && !flow.is_target(pc)
          && matches!(code.last().copied().map(super::fields),Some((Op::LoadK,key,_,_,name))
          if key == a+1 && Operand::method_key_in_register(&f.constants,name))
          && words.get(pc + 1).is_some_and(|lookup| {
            lookup.op == GetTable
              && lookup.a + 1 == a
              && lookup.b == b
              && lookup.c == a + 1
              && !flow.is_target(pc + 1)
          }) =>
      {
        pc += 1;
        abc(Op::Method, a - 1, b, a + 1)
      }
      Move => simple(Op::Move),
      LoadI | LoadF => Word::abx(Op::LoadK, a, literals.slot(ins.literal(), op == LoadF)),
      LoadK => Word::abx(Op::LoadK, a, bx),
      LoadKx => {
        pc += 1;
        Word::abx(Op::LoadK, a, words[pc].ax)
      }
      LoadFalse | FalseSkip | LoadTrue => abc(
        Op::LoadBool,
        a,
        usize::from(op == LoadTrue),
        usize::from(op == FalseSkip),
      ),
      LoadNil => {
        if a + b >= 256 {
          return Err(Error::InvalidLoadNilRange { pc });
        }
        abc(Op::LoadNil, a, a + b, 0)
      }
      // A non-string key cannot use GETTABUP. When the compiler
      // materializes the upvalue immediately before indexing it in
      // place, the key has already been evaluated.
      GetUpval
        if words.get(pc + 1).is_some_and(|next| {
          next.op == GetTable
            && next.a == a
            && next.b == a
            && next.c != a
            && !flow.is_target(pc + 1)
        }) =>
      {
        pc += 1;
        abc(Op::GetTabUp, a, b, words[pc].c)
          .with_origin(super::WordOrigin::UpvalueReceiver(a as u8))
      }
      GetUpval => simple(Op::GetUpval),
      SetUpval => simple(Op::SetUpval),
      GetTabUp if global(b, c) => Word::abx(Op::GetGlobal, a, c),
      GetTabUp => abc(Op::GetTabUp, a, b, constant(c)),
      SetTabUp if !k && global(a, b) => Word::abx(Op::SetGlobal, c, b),
      SetTabUp => abc(Op::SetTabUp, a, constant(b), value),
      GetTable | GetVarg => abc(Op::GetTable, a, b, c),
      GetI => abc(
        Op::GetTable,
        a,
        b,
        constant(literals.slot(c as isize, false)),
      ),
      GetField => abc(Op::GetTable, a, b, constant(c)),
      SetTable => abc(Op::SetTable, a, b, value),
      SetI => abc(
        Op::SetTable,
        a,
        constant(literals.slot(b as isize, false)),
        value,
      ),
      SetField => abc(Op::SetTable, a, constant(b), value),
      Method => abc(Op::Method, a, b, if lua55 { constant(c) } else { value }),
      NewTable | SetList => {
        // Both opcodes extend C by concatenating the payload above it.
        // The low part grew from eight bits to ten in Lua 5.5.
        let extended = op == NewTable || k;
        let mut size = c;
        if extended {
          let high = words[pc + 1].ax;
          if !k && high != 0 {
            return Err(Error::UnexpectedTablePayload { pc });
          }
          let full = (high as u64) << if lua55 { 10 } else { 8 };
          size += u32::try_from(full).map_err(|_| Error::TableSizeOverflow { pc })? as usize;
        }
        let word = if op == SetList {
          if size >= u32::MAX as usize {
            return Err(Error::SetListOverflow { pc });
          }
          abc(Op::SetList, a, b, size + 1)
        } else {
          if b > 32 {
            return Err(Error::InvalidHashSize { pc });
          }
          abc(Op::NewTable, a, size, b)
        };
        pc += usize::from(extended);
        word
      }
      AddI | AddK | SubK | MulK | ModK | PowK | DivK | IDivK | BandK | BorK | BxorK | ShlI
      | ShrI | Add | Sub | Mul | Mod | Pow | Div | IDiv | Band | Bor | Bxor | Shl | Shr => {
        let mm = *words.get(pc + 1).ok_or(Error::MissingMetamethod { pc })?;
        let word = binary(pc, ins, mm, &mut literals)?;
        pc += 1;
        word
      }
      MmBin | MmBinI | MmBinK => return Err(Error::UnpairedMetamethod { pc }),
      Unm => simple(Op::Unm),
      Bnot => simple(Op::Bnot),
      Not => simple(Op::Not),
      Len => simple(Op::Len),
      Concat => {
        if b < 2 || a + b > 256 {
          return Err(Error::InvalidConcatRange { pc });
        }
        abc(Op::Concat, a, a, a + b - 1)
      }
      // Lua 5.5 reserves a CLOSE after a goto. The B marker means
      // this is the unused placeholder, not a scope boundary.
      Close if lua55 && b == 1 && pc > 0 && words[pc - 1].op == Jmp => {
        starts[pc] = None;
        pc += 1;
        continue;
      }
      Close => abc(Op::Close, a, 0, 0),
      Tbc => abc(Op::Tbc, a, 0, 0),
      Eq | Le | Lt | EqK | EqI | LtI | LeI | GtI | GeI => {
        let rhs = match op {
          Eq | Le | Lt => b,
          EqK => constant(b),
          _ => constant(literals.slot(b as isize - 127, c != 0)),
        };
        let (left, right) = if matches!(op, GtI | GeI) {
          (rhs, a)
        } else {
          (a, rhs)
        };
        let cmp = match op {
          Eq | EqK | EqI => Op::Eq,
          Lt | LtI | GtI => Op::Lt,
          _ => Op::Le,
        };
        abc(cmp, k.into(), left, right)
      }
      Test => abc(Op::Test, a, 0, k.into()),
      TestSet => abc(Op::TestSet, a, b, k.into()),
      Call => abc(Op::Call, a, b, c),
      TailCall => simple(Op::TailCall),
      Return => simple(Op::Return),
      Return0 => abc(Op::Return, a, 1, 0),
      Return1 => abc(Op::Return, a, 2, 0),
      Jmp | ForPrep | ForLoop | TForPrep | TForLoop => {
        let (word, target) = flow.jump(pc)?;
        jumps.push((code.len(), target));
        word
      }
      TForCall => {
        if words.get(pc + 1).is_none_or(|w| w.op != TForLoop) {
          return Err(Error::UnpairedIteratorCall { pc });
        }
        abc(Op::TForLoop, a, 0, c)
      }
      Closure => {
        code.push(Word::abx(Op::Closure, a, bx));
        emit_bindings(f, bx, &mut code)?;
        pc += 1;
        continue;
      }
      Vararg => abc(Op::Vararg, a, c, 0),
      ErrNNil => abc(Op::CheckGlobal, a, bx, 0),
      VarargPrep => {
        pc += 1;
        continue;
      }
      ExtraArg => return Err(deluac_core::Error::UnexpectedExtraArg { pc }.into()),
    };
    code.push(result);
    pc += 1;
  }
  starts[pc] = Some(code.len());
  for (from, dest) in jumps {
    let target = starts
      .get(dest)
      .copied()
      .flatten()
      .ok_or(Error::InvalidJumpTarget { target: dest })?;
    patch_jump(&mut code, from, target)?;
  }
  Ok((code, starts))
}
