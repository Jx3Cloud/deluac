//! The analysis input. Only the bytecode front end constructs these.
//! Constants, names and capture descriptors borrow the decoded chunk.
//! Expanded instructions and local lifetimes use the same new word offsets.
use super::normalize::normalize;
use crate::func::{Constant, Function, LuaVersion, UpvalueBinding};
use anyhow::{bail, Result};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Signature {
  pub upvalues: u8,
  pub parameters: u8,
  pub varargs: Varargs,
  pub stack: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Varargs {
  Fixed,
  Variadic,
  // Lua 5.1 reserves an implicit "arg" slot even when reading ...
  // suppresses construction of the table.
  LegacySlot,
  LegacyTable,
}

impl Signature {
  fn decode(f: &Function) -> Result<Self> {
    let [upvalues, parameters, flag, stack] = f.signature;
    // Lua 5.3.2 and 5.3.3 mark a declared but unused vararg with 2.
    // Both encodings need the same parameter list in source.
    let varargs = match (f.version(), flag) {
      (_, 0) => Varargs::Fixed,
      (LuaVersion::Lua51, 3) => Varargs::LegacySlot,
      (LuaVersion::Lua51, 7) => Varargs::LegacyTable,
      (LuaVersion::Lua51 | LuaVersion::Lua53, 2) | (LuaVersion::Lua52 | LuaVersion::Lua53, 1) => {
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

  pub fn is_variadic(self) -> bool {
    self != Self::Fixed
  }
}

pub(crate) struct NormalizedPrototype<'a> {
  version: LuaVersion,
  pub environment: Option<usize>,
  pub signature: Signature,
  pub code: Cow<'a, [u32]>,
  pub constants: &'a [Constant],
  pub children: Vec<Self>,
  pub bindings: Option<&'a [UpvalueBinding]>,
  pub first_line: u64,
  pub last_line: u64,
  pub locals: Vec<(&'a [u8], u64, u64)>,
}

impl Function {
  pub(crate) fn for_lift(&self) -> Result<NormalizedPrototype<'_>> {
    NormalizedPrototype::build(self, self.environment_slot())
  }
}

impl<'a> NormalizedPrototype<'a> {
  fn build(f: &'a Function, environment: Option<usize>) -> Result<Self> {
    let signature = Signature::decode(f)?;
    let (code, starts) = match f.version() {
      LuaVersion::Lua51 => (Cow::Borrowed(f.code.as_slice()), Vec::new()),
      LuaVersion::Lua52 | LuaVersion::Lua53 => {
        let (code, starts) = normalize(f, environment)?;
        (Cow::Owned(code), starts)
      }
    };
    let remap = |offset: u64| {
      starts
        .get(offset as usize)
        .copied()
        .flatten()
        .map_or(offset, |pc| pc as u64)
    };
    let locals = f
      .locals
      .iter()
      .map(|(name, start, end)| (name.as_slice(), remap(*start), remap(*end)))
      .collect();
    let children = f
      .children
      .iter()
      .map(|child| {
        let inherited = environment.and_then(|slot| {
          child
            .bindings
            .as_deref()?
            .iter()
            .position(|binding| *binding == UpvalueBinding::Outer(slot as u8))
        });
        Self::build(child, inherited)
      })
      .collect::<Result<_>>()?;
    Ok(Self {
      version: f.version(),
      environment,
      signature,
      code,
      children,
      locals,
      constants: &f.constants,
      bindings: f.bindings.as_deref(),
      first_line: f.first_line,
      last_line: f.last_line,
    })
  }

  pub fn version(&self) -> LuaVersion {
    self.version
  }

  pub fn incoming_registers(&self) -> usize {
    usize::from(self.signature.parameters) + usize::from(self.signature.varargs.creates_arg())
  }

  pub fn argument_slots(&self) -> usize {
    usize::from(self.signature.parameters) + usize::from(self.signature.varargs.reserves_arg())
  }

  pub fn initial_write_base(&self, pc: usize) -> Option<usize> {
    let (op, a, ..) = super::fields(*self.code.get(pc)?);
    // Earlier slots can hold locals initialized to nil by the VM on entry.
    (!self.signature.varargs.creates_arg()
      && (matches!(op, 0..=6 | 10 | 11 | 37) || super::is_operator(op)))
    .then_some(a)
  }
}
