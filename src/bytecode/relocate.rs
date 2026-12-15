//! Adjust instruction offsets and expand closure bindings for Lua 5.2 and later.
use super::opcode::{Op, Word, JUMP_BIAS};
use crate::func::{Function, UpvalueBinding};
use anyhow::{bail, Context, Result};

pub(super) fn patch_jump(code: &mut [Word], at: usize, target: usize) -> Result<()> {
  let bx = target as i64 - at as i64 - 1 + JUMP_BIAS as i64;
  let bx = i32::try_from(bx).context("expanded jump out of range")?;
  code[at].set_bx(bx as u32 as usize);
  Ok(())
}

pub(super) fn emit_bindings(f: &Function, bx: usize, code: &mut Vec<Word>) -> Result<()> {
  let child = f.children.get(bx).context("unknown Lua child prototype")?;
  for binding in child
    .bindings
    .as_deref()
    .context("missing closure bindings")?
  {
    let (op, index) = match *binding {
      UpvalueBinding::Stack(r) if r < f.signature[3] => (Op::Move, r),
      UpvalueBinding::Outer(i) if i < f.signature[0] => (Op::GetUpval, i),
      _ => bail!("invalid closure binding"),
    };
    code.push(Word::abc(op, 0, usize::from(index), 0));
  }
  Ok(())
}
