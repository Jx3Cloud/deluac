//! The analysis input. Only the bytecode front end constructs these.
//! Constants, names and capture descriptors borrow the decoded chunk.
//! Expanded instructions and local lifetimes use the same new word offsets.
use super::{decode_words, Argument, Op, Word};
use crate::dialect::{CompilerProfile, SourceDialect};
use crate::func::{Constant, Function, LuaVersion, UpvalueBinding};
use anyhow::{bail, ensure, Result};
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
  fn decode(f: &Function) -> Result<Self> {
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
pub(crate) struct NormalizedCode<'a> {
  pub(super) words: Vec<Word>,
  children: &'a [Function],
  pub(super) compiler: CompilerProfile,
}

impl<'a> NormalizedCode<'a> {
  pub fn lua51(f: &'a Function) -> Result<Self> {
    ensure!(
      f.version() == LuaVersion::Lua51,
      "expected inline Lua 5.1 captures"
    );
    Ok(Self::new(f, decode_words(f)?))
  }

  fn new(f: &'a Function, words: Vec<Word>) -> Self {
    Self {
      words,
      children: &f.children,
      compiler: CompilerProfile::for_version(f.version()),
    }
  }

  pub(super) fn capture_count(&self, child: usize) -> Option<usize> {
    Some(usize::from(self.children.get(child)?.signature[0]))
  }

  pub fn arguments(&self) -> impl Iterator<Item = (usize, Argument)> + '_ {
    self.words.iter().enumerate().flat_map(|(pc, word)| {
      // LOADKX owns the reference even though its index follows it.
      let site = if word.op == Op::ExtraConstant {
        pc - 1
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

pub(crate) struct NormalizedPrototype<'a> {
  /// Width in bytes of lua_Number, including synthetic float constants.
  pub number: u8,
  pub compiler: CompilerProfile,
  pub language: SourceDialect,
  pub environment: Option<usize>,
  pub signature: Signature,
  pub code: NormalizedCode<'a>,
  pub constants: Cow<'a, [Constant]>,
  original_constants: usize,
  pub upvalue_kinds: &'a [u8],
  pub children: Vec<Self>,
  pub bindings: Option<&'a [UpvalueBinding]>,
  pub first_line: u64,
  pub last_line: u64,
  pub locals: Vec<(&'a [u8], u64, u64)>,
}

impl Function {
  pub(crate) fn for_lift(&self) -> Result<NormalizedPrototype<'_>> {
    self.for_lift_with_number(8)
  }

  pub(crate) fn for_lift_with_number(&self, number: u8) -> Result<NormalizedPrototype<'_>> {
    self.version().require_enabled()?;
    let language = SourceDialect::for_version(self.version());
    NormalizedPrototype::build(
      self,
      language,
      language.main_environment(self.signature[0]),
      number,
    )
  }
}

impl<'a> NormalizedPrototype<'a> {
  fn build(
    f: &'a Function,
    language: SourceDialect,
    environment: Option<usize>,
    number: u8,
  ) -> Result<Self> {
    let signature = Signature::decode(f)?;
    let constants = Cow::Borrowed(f.constants.as_slice());
    let (code, starts, constants) = match f.version() {
      #[cfg(any(feature = "lua52", feature = "lua53"))]
      LuaVersion::Lua52 | LuaVersion::Lua53 => {
        let (words, starts) = super::normalize::normalize(f, language, environment)?;
        (NormalizedCode::new(f, words), starts, constants)
      }
      #[cfg(any(feature = "lua54", feature = "lua55"))]
      LuaVersion::Lua54 | LuaVersion::Lua55 => {
        let mut constants = constants;
        let (words, mut starts) =
          super::lower_modern::normalize(f, language, environment, number, &mut constants)?;
        let mut code = NormalizedCode::new(f, words);
        if code.compiler.computed_upvalue_keys {
          let incoming =
            usize::from(signature.parameters) + usize::from(signature.varargs.has_vararg_slot());
          super::temporaries::fold_temporary_slots(&mut code, &mut starts, incoming)?;
        }
        (code, starts, constants)
      }
      _ => (
        NormalizedCode::lua51(f)?,
        Vec::<Option<usize>>::new(),
        constants,
      ),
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
        ensure!(
          child.version() == f.version(),
          "mixed Lua prototype versions"
        );
        let inherited = environment.and_then(|slot| {
          child
            .bindings
            .as_deref()?
            .iter()
            .position(|binding| *binding == UpvalueBinding::Outer(slot as u8))
        });
        Self::build(child, language, inherited, number)
      })
      .collect::<Result<_>>()?;
    Ok(Self {
      number,
      compiler: code.compiler,
      language,
      environment,
      signature,
      code,
      children,
      locals,
      constants,
      original_constants: f.constants.len(),
      upvalue_kinds: &f.upvalue_kinds,
      bindings: f.bindings.as_deref(),
      first_line: f.first_line,
      last_line: f.last_line,
    })
  }

  // Only these entries participate in name ordering and RK allocation.
  pub fn constant_pool(&self) -> &[Constant] {
    &self.constants[..self.original_constants]
  }

  // The implicit final return keeps the level of the outer block,
  // including when that return is unreachable in the source.
  pub fn final_local_count(&self) -> Option<usize> {
    let (op, base, count, ..) = super::fields(*self.code.last()?);
    (self.compiler.final_local_count
      && op == Op::Return
      && count == 1
      && base >= self.incoming_registers())
    .then_some(base)
  }

  pub fn needs_vararg_name(&self) -> bool {
    self.signature.varargs==Varargs::VarargTable
      || (self.signature.varargs==Varargs::VarargSlot && self.code.iter().any(|&word|{
        matches!(super::fields(word),(Op::GetTable,_,table,..) if table==usize::from(self.signature.parameters))
      }))
  }

  pub fn incoming_registers(&self) -> usize {
    usize::from(self.signature.parameters)
      + usize::from(
        self.signature.varargs.creates_arg() || self.signature.varargs.has_vararg_slot(),
      )
  }

  pub fn argument_slots(&self) -> usize {
    usize::from(self.signature.parameters)
      + usize::from(
        self.signature.varargs.reserves_arg() || self.signature.varargs.has_vararg_slot(),
      )
  }

  pub fn initial_write_base(&self, pc: usize) -> Option<usize> {
    let (op, a, ..) = super::fields(*self.code.get(pc)?);
    // Earlier slots can hold locals initialized to nil by the VM on entry.
    (!self.signature.varargs.creates_arg()
      && (op.is_plain_load() || op.is_operator() || matches!(op, Op::NewTable | Op::Vararg)))
    .then_some(a)
  }
}
