//! The analysis input. Only the bytecode front end constructs these.
//! Constants, names and capture descriptors borrow the decoded chunk.
//! Expanded instructions and local lifetimes use the same new word offsets.
use super::{NormalizedCode, Op, Signature, Varargs};
use crate::dialect::{CompilerProfile, SourceDialect};
use crate::func::{Chunk, Constant, Function, UpvalueBinding};
use crate::Result;
use std::borrow::Cow;

pub(crate) struct NormalizedPrototype<'a> {
  /// Preorder ID in the original chunk, retained when rendering a subtree.
  pub id: usize,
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

impl<'a> NormalizedPrototype<'a> {
  // A debug local occupies the slot above all active locals, including
  // anonymous compiler-generated bindings such as loop control variables.
  pub fn local_slots(&self) -> impl Iterator<Item = (usize, &'a [u8], u64, u64)> + '_ {
    let mut active = Vec::new();
    self
      .locals
      .iter()
      .enumerate()
      .filter_map(move |(index, &(name, start, end))| {
        // Lua 5.1 gives every parameter of an empty function the empty
        // range 0..0. They still occupy distinct slots in the signature.
        if index >= usize::from(self.signature.parameters) || start != 0 {
          active.retain(|to| *to > start);
        }
        let r = active.len();
        active.push(end);
        (r < usize::from(self.signature.stack)).then_some((r, name, start, end))
      })
  }

  pub fn from_chunk(chunk: &'a Chunk) -> Result<Self> {
    Self::from_function(&chunk.main, chunk.layout.number)
  }

  pub fn from_function(f: &'a Function, number: u8) -> Result<Self> {
    Self::with_environment(f, f.main_environment(), number, 0)
  }

  pub fn with_environment(
    f: &'a Function,
    environment: Option<usize>,
    number: u8,
    mut id: usize,
  ) -> Result<Self> {
    crate::require_enabled(f.version())?;
    let language = SourceDialect::for_version(f.version());
    Self::build(f, language, environment, number, &mut id)
  }

  fn build(
    f: &'a Function,
    language: SourceDialect,
    environment: Option<usize>,
    number: u8,
    next: &mut usize,
  ) -> Result<Self> {
    let id = *next;
    *next += 1;
    let signature = Signature::decode(f)?;
    let compiler = CompilerProfile::for_version(f.version());
    let constants = Cow::Borrowed(f.constants.as_slice());
    let (code, starts, constants) = match f.version() {
      #[cfg(any(feature = "lua52", feature = "lua53"))]
      crate::func::LuaVersion::Lua52 | crate::func::LuaVersion::Lua53 => {
        let (words, starts) = super::normalize::normalize(f, language, environment)?;
        (NormalizedCode::new(f, words), starts, constants)
      }
      #[cfg(any(feature = "lua54", feature = "lua55"))]
      crate::func::LuaVersion::Lua54 | crate::func::LuaVersion::Lua55 => {
        let mut constants = constants;
        let (words, mut starts) =
          super::lower_modern::normalize(f, language, environment, number, &mut constants)?;
        let mut code = NormalizedCode::new(f, words);
        if compiler.computed_upvalue_keys {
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
        if child.version() != f.version() {
          return Err(
            deluac_core::Error::MixedVersions {
              parent: f.version(),
              child: child.version(),
            }
            .into(),
          );
        }
        let inherited = child.inherited_environment(environment);
        Self::build(child, language, inherited, number, next)
      })
      .collect::<Result<_>>()?;
    Ok(Self {
      id,
      number,
      compiler,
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
