//! Iterate original instructions without lifting or executing the chunk.
#[cfg(any(feature = "lua54", feature = "lua55"))]
use crate::bytecode::modern;
use crate::bytecode::{wire_instructions, Op};
use crate::{Chunk, Error, Function, Result};

pub use crate::bytecode::Argument;

/// An opcode in the instruction set of the input chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opcode {
  /// The six-bit instruction sets of Lua 5.1, 5.2 and 5.3.
  Classic(Op),
  /// The seven-bit instruction sets of Lua 5.4 and 5.5.
  #[cfg(any(feature = "lua54", feature = "lua55"))]
  Modern(modern::Opcode),
}

impl Opcode {
  pub fn mnemonic(self) -> &'static str {
    match self {
      Self::Classic(op) => op.mnemonic(),
      #[cfg(any(feature = "lua54", feature = "lua55"))]
      Self::Modern(op) => op.mnemonic(),
    }
  }

  fn is_extra(self) -> bool {
    match self {
      Self::Classic(op) => matches!(op, Op::Block | Op::ExtraArg | Op::ExtraConstant),
      #[cfg(any(feature = "lua54", feature = "lua55"))]
      Self::Modern(op) => op == modern::Opcode::ExtraArg,
    }
  }
}

/// A logical instruction in a single prototype. Offsets count original words,
/// including inline captures and extra operands.
#[derive(Clone, Copy, Debug)]
pub struct Instruction<'a> {
  /// Zero-based index in [Function::code].
  pub pc: usize,
  pub opcode: Opcode,
  /// Typed operands of the first word, including any unused fields.
  pub arguments: [Argument; 4],
  /// Extended constant index or list/table operand, when present.
  pub extra: Option<Argument>,
  /// The complete encoding, including the opcode and all of its payload words.
  pub words: &'a [u32],
}

impl Function {
  /// Decode this prototype only. A Lua 5.1 CLOSURE owns its capture descriptors.
  /// SETLIST blocks and EXTRAARG operands also belong to the preceding instruction.
  pub fn instructions(&self) -> Result<Vec<Instruction<'_>>> {
    let mut words = wire_instructions(self)?.into_iter().enumerate().peekable();
    let mut instructions = Vec::with_capacity(words.len());
    while let Some((pc, word)) = words.next() {
      let mut end = pc + 1;
      let mut extra = None;
      if let Argument::Prototype(index) = word.arguments[1] {
        let child = self
          .children
          .get(index)
          .ok_or(Error::UnknownChild { pc, index })?;
        if !self.version.has_bindings() {
          for _ in 0..child.signature[0] {
            let (_, binding) = words.next().ok_or(Error::MissingClosureBinding)?;
            if !matches!(binding.opcode, Opcode::Classic(Op::Move | Op::GetUpval)) {
              return Err(Error::InvalidClosureBinding { pc: end });
            }
            end += 1;
          }
        }
      } else if let Some((_, payload)) = words.next_if(|(_, next)| next.opcode.is_extra()) {
        extra = Some(payload.arguments[0]);
        end += 1;
      }
      instructions.push(Instruction {
        pc,
        opcode: word.opcode,
        arguments: word.arguments,
        extra,
        words: &self.code[pc..end],
      });
    }
    Ok(instructions)
  }
}

impl Chunk {
  /// Visit the main function, then each nested prototype in depth-first order.
  /// The empty path denotes the main function. Child indices are zero-based.
  pub fn walk_instructions<'a>(
    &'a self,
    mut visit: impl FnMut(&[usize], &'a Function, Instruction<'a>),
  ) -> Result<()> {
    self.visit_prototypes(|path, function, _| {
      for instruction in function.instructions()? {
        visit(path, function, instruction);
      }
      Ok(())
    })
  }

  pub(crate) fn visit_prototypes<'a>(
    &'a self,
    mut visit: impl FnMut(&[usize], &'a Function, Option<usize>) -> Result<()>,
  ) -> Result<()> {
    fn walk<'a>(
      function: &'a Function,
      environment: Option<usize>,
      path: &mut Vec<usize>,
      visit: &mut impl FnMut(&[usize], &'a Function, Option<usize>) -> Result<()>,
    ) -> Result<()> {
      visit(path, function, environment)?;
      for (index, child) in function.children.iter().enumerate() {
        if child.version != function.version {
          return Err(Error::MixedVersions {
            parent: function.version,
            child: child.version,
          });
        }
        path.push(index);
        walk(child, child.inherited_environment(environment), path, visit)?;
        path.pop();
      }
      Ok(())
    }
    walk(
      &self.main,
      self.main.main_environment(),
      &mut Vec::new(),
      &mut visit,
    )
  }
}
