//! Signatures and the register code shared by graph and reference analysis.
use super::{decode_words, Argument, Op, Word};
use crate::func::{Function, LuaVersion};
use anyhow::{bail, ensure, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signature {
  pub upvalues: u8,
  pub parameters: u8,
  pub varargs: Varargs,
  pub stack: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Varargs {
  Fixed,
  Variadic,
  // Lua 5.5 reserves an extra parameter slot even when the vararg
  // table is only accessed through GETVARG.
  VarargSlot,
  VarargTable,
  // Lua 5.1 reserves an implicit "arg" slot even when reading ...
  // suppresses construction of the table.
  LegacySlot,
  LegacyTable,
}

impl Signature {
  pub fn decode(f: &Function) -> Result<Self> {
    let [upvalues, parameters, flag, stack] = f.signature;
    // Lua 5.3.2 and 5.3.3 mark a declared but unused vararg with 2.
    // Both encodings need the same parameter list in source.
    let varargs = match (f.version(), flag) {
      (_, 0) => Varargs::Fixed,
      (LuaVersion::Lua51, 3) => Varargs::LegacySlot,
      (LuaVersion::Lua51, 7) => Varargs::LegacyTable,
      (LuaVersion::Lua55, 1) if f.first_line != 0 || f.signature[1] != 0 => Varargs::VarargSlot,
      (LuaVersion::Lua55, 2) => Varargs::VarargTable,
      (LuaVersion::Lua51 | LuaVersion::Lua53, 2)
      | (LuaVersion::Lua52 | LuaVersion::Lua53 | LuaVersion::Lua54 | LuaVersion::Lua55, 1) => {
        Varargs::Variadic
      }
      (version, flag) => bail!("invalid Lua {version} vararg flag {flag}"),
    };
    Ok(Self {
      upvalues,
      parameters,
      varargs,
      stack,
    })
  }

  pub fn same_parameters_and_captures(self, other: Self) -> bool {
    self.upvalues == other.upvalues
      && self.parameters == other.parameters
      && self.varargs == other.varargs
  }
}

impl Varargs {
  pub fn reserves_arg(self) -> bool {
    matches!(self, Self::LegacySlot | Self::LegacyTable)
  }

  pub fn creates_arg(self) -> bool {
    self == Self::LegacyTable
  }

  pub fn has_vararg_slot(self) -> bool {
    matches!(self, Self::VarargSlot | Self::VarargTable)
  }

  pub fn is_variadic(self) -> bool {
    self != Self::Fixed
  }
}

/// The graph needs only this function's normalized words and the capture
/// counts for its closure instructions. Reference comparisons can therefore
/// visit a Lua 5.1 tree once without lifting a subtree for every child.
pub struct NormalizedCode<'a> {
  pub words: Vec<Word>,
  children: &'a [Function],
  pub version: LuaVersion,
}

impl<'a> NormalizedCode<'a> {
  pub fn lua51(f: &'a Function) -> Result<Self> {
    ensure!(
      f.version() == LuaVersion::Lua51,
      "expected inline Lua 5.1 captures"
    );
    Ok(Self::new(f, decode_words(f)?))
  }

  pub fn new(f: &'a Function, words: Vec<Word>) -> Self {
    Self {
      words,
      children: &f.children,
      version: f.version(),
    }
  }

  pub(super) fn capture_count(&self, child: usize) -> Option<usize> {
    Some(usize::from(self.children.get(child)?.signature[0]))
  }

  pub fn arguments(&self) -> impl Iterator<Item = (usize, Argument)> + '_ {
    self.words.iter().enumerate().flat_map(|(pc, word)| {
      // LOADKX owns the reference even though its index follows it.
      let site = if word.op == Op::ExtraConstant {
        pc.saturating_sub(1)
      } else {
        pc
      };
      word.arguments().into_iter().map(move |arg| (site, arg))
    })
  }
}

impl std::ops::Deref for NormalizedCode<'_> {
  type Target = [Word];

  fn deref(&self) -> &[Word] {
    &self.words
  }
}
