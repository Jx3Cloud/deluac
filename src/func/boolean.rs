use super::{Function, LuaVersion};
use crate::bytecode::{decode_words, fields, jump_target, Op, Word};

#[derive(PartialEq, Eq)]
enum Instruction<'a> {
  Words(&'a [Word]),
  Jump {
    op: Op,
    register: usize,
    target: usize,
  },
  Boolean {
    input: usize,
    result: usize,
    inverted: bool,
  },
}

impl Function {
  /// Check the instructions of this prototype after collapsing equivalent
  /// Lua 5.1 boolean conversions. The caller compares number models and children.
  pub fn instructions_differ_only_in_boolean_coercion(&self, other: &Self) -> bool {
    self.version() == LuaVersion::Lua51
      && other.version() == LuaVersion::Lua51
      && self.code != other.code
      && self.signature == other.signature
      && self.constants == other.constants
      && match (decode_words(self), decode_words(other)) {
        (Ok(a), Ok(b)) => {
          matches!((normalized(self, &a), normalized(other, &b)), (Some(a), Some(b)) if a == b)
        }
        _ => false,
      }
  }
}

// The parser lowers `value and true or false` through conditional lists.
// Lua 5.1.4 can jump unconditionally from the literal true. Lua 5.1.5
// writes true and tests it before joining the false edge.
pub(crate) fn literal_boolean_tail(code: &[Word], pc: usize) -> Option<(usize, usize)> {
  let word = |offset| code.get(pc + offset).copied().map(fields);
  let jump = |from, to| {
    matches!(word(from), Some((Op::Jmp, 0, ..))) && jump_target(code, pc + from) == Some(pc + to)
  };
  let (result, len) = if jump(1, 3) {
    let (Op::LoadBool, result, 0, 0, _) = word(3)? else {
      return None;
    };
    if !jump(2, 6)
      || !jump(4, 7)
      || !matches!(word(5), Some((Op::LoadBool, r, 0, 1, _)) if r == result)
      || !matches!(word(6), Some((Op::LoadBool, r, 1, 0, _)) if r == result)
    {
      return None;
    }
    (result, 7)
  } else {
    let (Op::LoadBool, result, 1, 0, _) = word(2)? else {
      return None;
    };
    if !jump(1, 5)
      || !matches!(word(3), Some((Op::Test, r, 0, 1, _)) if r == result)
      || !jump(4, 6)
      || !matches!(word(5), Some((Op::LoadBool, r, 0, 0, _)) if r == result)
    {
      return None;
    }
    (result, 6)
  };
  Some((result, pc + len))
}

fn coercion(code: &[Word], pc: usize, stack: usize) -> Option<(Instruction<'_>, usize)> {
  let (input, result, inverted, len) = match fields(code[pc]) {
    (Op::Not, dst, src, 0, _) => {
      let doubled = code
        .get(pc + 1)
        .is_some_and(|word| matches!(fields(*word), (Op::Not, a, b, 0, _) if a == dst && b == dst));
      (src, dst, !doubled, 1 + usize::from(doubled))
    }
    (Op::Test, input, 0, sense @ 0..=1, _) => {
      let (result, end) = literal_boolean_tail(code, pc)?;
      (input, result, sense != 0, end - pc)
    }
    _ => return None,
  };
  (input < stack && result < stack).then_some((
    Instruction::Boolean {
      input,
      result,
      inverted,
    },
    len,
  ))
}

fn normalized<'a>(f: &Function, code: &'a [Word]) -> Option<Vec<Instruction<'a>>> {
  let mut instructions = Vec::new();
  let mut starts = vec![None; code.len()];
  let mut skips = Vec::new();
  let mut pc = 0;
  let mut has_coercion = false;
  while pc < code.len() {
    starts[pc] = Some(instructions.len());
    if let Some((instruction, words)) = coercion(code, pc, usize::from(f.signature[3])) {
      instructions.push(instruction);
      has_coercion = true;
      pc += words;
      continue;
    }
    let (op, register, _, c, bx) = fields(code[pc]);
    let words = match op {
      Op::SetList if c == 0 => 2,
      Op::Closure => 1 + usize::from(f.children.get(bx)?.signature[0]),
      _ => 1,
    };
    let instruction = if matches!(op, Op::Jmp | Op::ForLoop | Op::ForPrep) {
      Instruction::Jump {
        op,
        register,
        target: jump_target(code, pc)?,
      }
    } else {
      if (op.is_test() || op == Op::TForLoop)
        && code.get(pc + 1).is_none_or(|word| word.op != Op::Jmp)
      {
        return None;
      }
      if (op.is_test() || op == Op::TForLoop) || op == Op::LoadBool && c != 0 {
        skips.push((pc + 2, instructions.len() + 2));
      }
      Instruction::Words(code.get(pc..pc + words)?)
    };
    instructions.push(instruction);
    pc += words;
  }
  // A branch must still reach the same instruction after the words inside a
  // conversion have been collapsed. This also excludes entries into its body.
  if !has_coercion
    || skips
      .iter()
      .any(|&(pc, index)| starts.get(pc) != Some(&Some(index)))
  {
    return None;
  }
  for instruction in &mut instructions {
    if let Instruction::Jump { target, .. } = instruction {
      *target = (*starts.get(*target)?)?;
    }
  }
  Some(instructions)
}
