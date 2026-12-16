use crate::{Error, Result};
use std::borrow::Cow;

pub mod boolean;
mod compact;
mod constants;
mod references;

pub const LUA: &[u8; 4] = b"\x1bLua";

mod layout;
use layout::{BindingLayout, Counts, SourcePosition, StringLayout};
pub use layout::{Layout, LuaVersion};

/// A function's position and inherited environment in the original chunk.
#[derive(Clone, Copy)]
pub struct Prototype<'a> {
  pub id: usize,
  pub parent: Option<usize>,
  pub depth: usize,
  pub environment: Option<usize>,
  pub function: &'a Function,
}

pub struct Chunk {
  pub layout: Layout,
  pub main: Function,
}

/// A closure captures a stack slot or an enclosing upvalue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpvalueBinding {
  Stack(u8),
  Outer(u8),
}

#[derive(Clone)]
pub struct Function {
  /// Dialect of the original instruction words, shared by all children.
  pub version: LuaVersion,
  /// Includes a trailing zero in memory. Empty means the source was omitted.
  pub source: Vec<u8>,
  pub first_line: u64,
  pub last_line: u64,
  pub signature: [u8; 4], // upvalues, parameters, vararg flags, stack
  pub code: Vec<u32>,
  pub constants: Vec<Constant>,
  pub children: Vec<Function>,
  pub lines: Vec<u64>,
  /// PCs stored as absolute entries in a compressed line table.
  pub line_anchors: Vec<usize>,
  pub locals: Vec<(Vec<u8>, u64, u64)>,
  /// Debug names, including their terminating zero. A missing name is an
  /// empty vector, distinct from a serialized empty string (`[0]`).
  pub upvalues: Vec<Vec<u8>>,
  /// Executable bindings survive debug stripping. Lua 5.1 places them in
  /// the enclosing CLOSURE instruction instead.
  pub bindings: Option<Vec<UpvalueBinding>>,
  /// One variable kind per capture from Lua 5.4 onward, including in
  /// stripped prototypes. Earlier chunk formats have no kind bytes.
  pub upvalue_kinds: Vec<u8>,
}

impl Function {
  pub fn version(&self) -> LuaVersion {
    self.version
  }

  /// Environment slot when the VM loads this function as the root of a chunk.
  pub fn main_environment(&self) -> Option<usize> {
    self.version.main_environment(self.signature[0])
  }

  /// Follow the enclosing environment through closure bindings, even without debug names.
  pub fn inherited_environment(&self, parent: Option<usize>) -> Option<usize> {
    let slot = u8::try_from(parent?).ok()?;
    self
      .bindings
      .as_deref()?
      .iter()
      .position(|binding| *binding == UpvalueBinding::Outer(slot))
  }

  /// Compare this prototype's executable fields, excluding debug data and child bodies.
  pub fn same_prototype_code(&self, other: &Self) -> bool {
    self.version == other.version
      && self.signature == other.signature
      && self.bindings == other.bindings
      && self.upvalue_kinds == other.upvalue_kinds
      && self.code == other.code
      && self.constants == other.constants
      && self.children.len() == other.children.len()
  }

  /// Compare executable instructions while allowing a differing suffix that
  /// control flow cannot reach. Callers must also compare Lua number models.
  pub fn differs_only_after_last_reachable_instruction(&self, other: &Self) -> bool {
    self.version.is_enabled()
      && self.version == other.version
      && self.signature == other.signature
      && self.bindings == other.bindings
      && self.upvalue_kinds == other.upvalue_kinds
      && self.constants == other.constants
      && self.children.len() == other.children.len()
      && (self.code == other.code
        || self.version() == LuaVersion::Lua51
          && crate::bytecode::NormalizedCode::lua51(self).is_ok_and(|code| {
            crate::bytecode::InstructionGraph::for_code(&code).stays_in_prefix(
              self
                .code
                .iter()
                .zip(&other.code)
                .take_while(|(a, b)| a == b)
                .count(),
            )
          }))
      && self
        .children
        .iter()
        .zip(&other.children)
        .all(|(a, b)| a.differs_only_after_last_reachable_instruction(b))
  }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Constant {
  Nil,
  Bool(bool),
  /// Original lua_Number bits, including NaN payloads.
  Number(u64),
  /// Signed lua_Integer value in a Lua 5.3 or later chunk.
  Integer(i64),
  /// A string including its terminating zero, also for Lua 5.3 short strings.
  String(Vec<u8>),
  /// Lua 5.3 and later write a distinct tag for long strings. Its threshold is a
  /// build option independent of the length prefix in the chunk.
  LongString(Vec<u8>),
}

impl Constant {
  /// Both string kinds use the same in-memory representation.
  pub fn as_string(&self) -> Option<&[u8]> {
    match self {
      Self::String(bytes) | Self::LongString(bytes) => Some(bytes),
      _ => None,
    }
  }

  // A literal constant other than nil or a boolean is always truthy
  // and takes a constant slot even when used as a condition.
  pub fn is_truthy_literal(&self) -> bool {
    self.is_number() || self.as_string().is_some()
  }

  pub fn is_number(&self) -> bool {
    matches!(self, Self::Integer(_) | Self::Number(_))
  }
}

struct Reader<'a> {
  data: &'a [u8],
  length: usize,
  strings: Vec<&'a [u8]>,
  layout: Layout,
  version: LuaVersion,
}

impl<'a> Reader<'a> {
  fn take(&mut self, n: usize) -> Result<&'a [u8]> {
    let (head, tail) = self.data.split_at_checked(n).ok_or(Error::TruncatedChunk)?;
    self.data = tail;
    Ok(head)
  }

  fn byte(&mut self) -> Result<u8> {
    Ok(self.take(1)?[0])
  }

  fn unsigned(&mut self, width: u8) -> Result<u64> {
    let le = self.layout.little_endian;
    let raw = self.take(width as usize)?;
    let mut bytes = [0; 8];
    if le {
      bytes[..raw.len()].copy_from_slice(raw);
      Ok(u64::from_le_bytes(bytes))
    } else {
      bytes[8 - raw.len()..].copy_from_slice(raw);
      Ok(u64::from_be_bytes(bytes))
    }
  }

  fn int(&mut self) -> Result<u64> {
    let width = self.layout.int;
    let n = if self.version.format().counts != Counts::Fixed {
      self.varint()?
    } else {
      self.unsigned(width)?
    };
    if n >> (width * 8 - 1) != 0 {
      return Err(Error::NegativeInt);
    }
    Ok(n)
  }

  fn string(&mut self) -> Result<Vec<u8>> {
    let format = self.version.format().strings;
    let size = match format {
      StringLayout::Terminated => self.unsigned(self.layout.size_t)?,
      StringLayout::Variable | StringLayout::Shared => self.varint()?,
      StringLayout::Compact => match self.byte()? {
        0xff => {
          let size = self.unsigned(self.layout.size_t)?;
          if size < 0xff {
            return Err(Error::InvalidStringLength);
          }
          size
        }
        n => u64::from(n),
      },
    };
    if size == 0 {
      if format == StringLayout::Shared {
        let index = usize::try_from(self.varint()?)?;
        if index > 0 {
          return Ok(
            self
              .strings
              .get(index - 1)
              .ok_or(Error::InvalidStringReference(index))?
              .to_vec(),
          );
        }
      }
      return Ok(Vec::new());
    }
    if matches!(format, StringLayout::Compact | StringLayout::Variable) {
      // The prefix counts a terminator which is absent on the wire.
      let mut bytes = self.take((size - 1).try_into()?)?.to_vec();
      bytes.push(0);
      return Ok(bytes);
    }
    let data = self.take(size.try_into()?)?;
    if data.last() != Some(&0) {
      return Err(Error::UnterminatedString);
    }
    if format == StringLayout::Shared {
      self.strings.push(data);
    }
    Ok(data.to_vec())
  }

  fn list<T>(&mut self, mut read: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
    let n = self.int()?;
    self.items(n, &mut read)
  }

  fn items<T>(&mut self, n: u64, mut read: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
    if n > self.data.len() as u64 {
      return Err(Error::InvalidVectorCount(n));
    }
    // Grow with the elements actually decoded.
    let mut values = Vec::new();
    for _ in 0..n {
      values.push(read(self)?);
    }
    Ok(values)
  }

  fn bindings(&mut self, kinds: &mut Vec<u8>) -> Result<Vec<UpvalueBinding>> {
    self.list(|r| {
      let binding = match r.byte()? {
        0 => UpvalueBinding::Outer(r.byte()?),
        1 => UpvalueBinding::Stack(r.byte()?),
        flag => return Err(Error::InvalidUpvalueBinding(flag)),
      };
      if r.version.format().upvalue_kinds {
        kinds.push(r.byte()?);
      }
      Ok(binding)
    })
  }

  fn function(&mut self, depth: usize) -> Result<Function> {
    if depth >= 200 {
      return Err(Error::ExcessiveNesting);
    }
    let format = self.version.format();
    let mut source = if format.source == SourcePosition::Debug {
      Vec::new()
    } else {
      self.string()?
    };
    let first_line = self.int()?;
    let last_line = self.int()?;
    let mut signature = [0; 4];
    let start = usize::from(self.version.has_bindings());
    signature[start..].copy_from_slice(self.take(4 - start)?);
    let n = self.int()?;
    self.align(self.layout.instruction)?;
    let code = self.items(n, |r| Ok(r.unsigned(r.layout.instruction)?.try_into()?))?;
    let constants = self.list(Self::constant)?;
    let mut upvalue_kinds = Vec::new();
    let mut bindings = (format.bindings == BindingLayout::BeforeChildren)
      .then(|| self.bindings(&mut upvalue_kinds))
      .transpose()?;
    let children = self.list(|r| r.function(depth + 1))?;
    if format.bindings == BindingLayout::AfterChildren {
      bindings = Some(self.bindings(&mut upvalue_kinds)?);
    }
    if format.source == SourcePosition::Debug {
      source = self.string()?;
    }
    if let Some(bindings) = &bindings {
      signature[0] = bindings
        .len()
        .try_into()
        .map_err(|_| Error::TooManyUpvalues(bindings.len()))?;
    }
    let (lines, line_anchors) = self.lines(first_line, code.len())?;
    let locals = self.list(|r| Ok((r.string()?, r.int()?, r.int()?)))?;
    let upvalues = self.list(Self::string)?;
    Ok(Function {
      version: self.version,
      source,
      first_line,
      last_line,
      signature,
      code,
      constants,
      children,
      lines,
      line_anchors,
      locals,
      upvalues,
      bindings,
      upvalue_kinds,
    })
  }
}

impl Chunk {
  pub fn version(&self) -> LuaVersion {
    self.main.version()
  }

  /// Visit the main prototype and then each child subtree in bytecode order.
  /// IDs start at zero and are independent of source lines and debug tables.
  pub fn prototypes(&self) -> impl Iterator<Item = Prototype<'_>> {
    let mut pending = vec![(&self.main, None, 0, self.main.main_environment())];
    let mut next = 0;
    std::iter::from_fn(move || {
      let (function, parent, depth, environment) = pending.pop()?;
      let id = next;
      next += 1;
      pending.extend(function.children.iter().rev().map(|child| {
        (
          child,
          Some(id),
          depth + 1,
          child.inherited_environment(environment),
        )
      }));
      Some(Prototype {
        id,
        parent,
        depth,
        environment,
        function,
      })
    })
  }

  /// Discard the optional debug tables recursively, as with `luac -s`.
  /// Keep definition ranges, binding descriptors and executable upvalue counts.
  pub fn strip_debug(&mut self) {
    fn strip(f: &mut Function) {
      f.source.clear();
      f.lines.clear();
      f.line_anchors.clear();
      f.locals.clear();
      f.upvalues.clear();
      for child in &mut f.children {
        strip(child);
      }
    }
    strip(&mut self.main);
  }

  /// Fill missing Lua 5.1 upvalue names throughout the prototype tree.
  ///
  /// Lua 5.1 bounds its debug upvalue API by the name table. Use empty Lua
  /// strings for unnamed slots so they remain accessible after stripping.
  /// Returns the number of slots filled. Other versions are left untouched.
  pub fn repair_lua51_upvalue_names(&mut self) -> usize {
    fn repair(f: &mut Function) -> usize {
      if f.version() != LuaVersion::Lua51 {
        return 0;
      }
      let count = usize::from(f.signature[0]);
      if f.upvalues.len() < count {
        f.upvalues.resize_with(count, Vec::new);
      }
      let mut filled = 0;
      for name in f.upvalues.iter_mut().take(count) {
        if name.is_empty() {
          name.push(0);
          filled += 1;
        }
      }
      filled + f.children.iter_mut().map(repair).sum::<usize>()
    }
    repair(&mut self.main)
  }

  /// Convert trusted bytecode to another layout within its original dialect.
  ///
  /// A matching header returns the borrowed input without interpreting the
  /// body. Use [Self::decode] when you need to validate the whole chunk.
  pub fn convert_layout(input: &[u8], target: Layout) -> Result<Cow<'_, [u8]>> {
    let reader = Reader::from_header(input)?;
    if reader.layout == target {
      return Ok(Cow::Borrowed(input));
    }
    Ok(Cow::Owned(Self::decode_body(reader)?.encode(target)?))
  }

  pub fn decode(input: &[u8]) -> Result<Self> {
    Self::decode_body(Reader::from_header(input)?)
  }

  fn decode_body(mut reader: Reader<'_>) -> Result<Self> {
    let chunk = Self::read(&mut reader)?;
    if !reader.data.is_empty() {
      return Err(Error::TrailingBytes(reader.data.len()));
    }
    Ok(chunk)
  }

  /// Read one complete chunk and return any trailing bytes separately.
  /// Header and prototype validation are the same as in [Self::decode].
  pub fn decode_prefix(input: &[u8]) -> Result<(Self, &[u8])> {
    let mut reader = Reader::from_header(input)?;
    let chunk = Self::read(&mut reader)?;
    Ok((chunk, reader.data))
  }

  fn read(reader: &mut Reader<'_>) -> Result<Self> {
    let main_upvalues = reader
      .version
      .format()
      .main_upvalue_count
      .then(|| reader.byte())
      .transpose()?;
    let main = reader.function(0).map_err(|source| Error::Decode {
      offset: reader.length - reader.data.len(),
      source: Box::new(source),
    })?;
    if main_upvalues.is_some_and(|n| n != main.signature[0]) {
      return Err(Error::MainUpvalueCount);
    }
    Ok(Self {
      layout: reader.layout,
      main,
    })
  }

  /// Serialize for an explicitly supplied Lua VM layout. Never derive field
  /// sizes from Rust types. Different arithmetic models need a matching VM.
  pub fn encode(&self, target: Layout) -> Result<Vec<u8>> {
    let mut writer = Writer::with_header(target, self.version())?;
    if !self.layout.same_number_model(target) {
      return Err(Error::NumberModelMismatch {
        chunk: self.layout,
        target,
      });
    }
    if self.version().format().main_upvalue_count {
      writer.data.push(self.main.signature[0]);
    }
    writer.function(&self.main)?;
    Ok(writer.data)
  }
}

struct Writer {
  data: Vec<u8>,
  strings: std::collections::HashMap<Vec<u8>, u64>,
  layout: Layout,
  version: LuaVersion,
}
impl Writer {
  fn unsigned(&mut self, width: u8, n: u64) -> Result<()> {
    if width != 8 && n >= (1u64 << (8 * width)) {
      return Err(Error::UnsignedOverflow { value: n, width });
    }
    let width = width as usize;
    if self.layout.little_endian {
      self.data.extend_from_slice(&n.to_le_bytes()[..width]);
    } else {
      self.data.extend_from_slice(&n.to_be_bytes()[8 - width..]);
    }
    Ok(())
  }

  fn int(&mut self, n: u64) -> Result<()> {
    let width = self.layout.int;
    if n >> (8 * width - 1) != 0 {
      return Err(Error::SignedOverflow { value: n, width });
    }
    if self.version.format().counts != Counts::Fixed {
      self.varint(n);
      Ok(())
    } else {
      self.unsigned(width, n)
    }
  }

  fn string(&mut self, bytes: &[u8]) -> Result<()> {
    if !bytes.is_empty() && bytes.last() != Some(&0) {
      return Err(Error::UnterminatedString);
    }
    let format = self.version.format().strings;
    let size = bytes.len() as u64;
    match format {
      StringLayout::Shared => {
        let reference = if bytes.is_empty() {
          Some(0)
        } else {
          self.strings.get(bytes).copied()
        };
        if let Some(index) = reference {
          self.varint(0);
          self.varint(index);
          return Ok(());
        }
        self
          .strings
          .insert(bytes.to_vec(), self.strings.len() as u64 + 1);
        self.varint(size);
      }
      StringLayout::Variable => self.varint(size),
      StringLayout::Terminated => self.unsigned(self.layout.size_t, size)?,
      StringLayout::Compact if size < 0xff => self.data.push(size as u8),
      StringLayout::Compact => {
        self.data.push(0xff);
        self.unsigned(self.layout.size_t, size)?;
      }
    }
    let contents = if matches!(format, StringLayout::Compact | StringLayout::Variable) {
      bytes.strip_suffix(&[0]).unwrap_or(bytes)
    } else {
      bytes
    };
    self.data.extend_from_slice(contents);
    Ok(())
  }

  fn bindings(&mut self, f: &Function) -> Result<()> {
    let bindings = f.bindings.as_deref().ok_or(Error::MissingBindings)?;
    if bindings.len() != usize::from(f.signature[0]) {
      return Err(Error::UpvalueCount);
    }
    self.int(bindings.len() as u64)?;
    let has_kinds = self.version.format().upvalue_kinds;
    if f.upvalue_kinds.len() != if has_kinds { bindings.len() } else { 0 } {
      return Err(Error::UpvalueKindCount);
    }
    for (i, binding) in bindings.iter().enumerate() {
      self.data.extend(match *binding {
        UpvalueBinding::Outer(index) => [0, index],
        UpvalueBinding::Stack(index) => [1, index],
      });
      if has_kinds {
        self.data.push(f.upvalue_kinds[i]);
      }
    }
    Ok(())
  }

  fn function(&mut self, f: &Function) -> Result<()> {
    if f.version() != self.version {
      return Err(Error::MixedVersions {
        parent: self.version,
        child: f.version(),
      });
    }
    if f.bindings.is_some() != self.version.has_bindings() {
      return Err(Error::InconsistentBindings(self.version));
    }
    let format = self.version.format();
    if format.source == SourcePosition::Start {
      self.string(&f.source)?;
    }
    self.int(f.first_line)?;
    self.int(f.last_line)?;
    self
      .data
      .extend_from_slice(&f.signature[usize::from(f.bindings.is_some())..]);
    self.int(f.code.len() as u64)?;
    self.align(self.layout.instruction);
    for &word in &f.code {
      self.unsigned(self.layout.instruction, u64::from(word))?;
    }
    self.int(f.constants.len() as u64)?;
    for constant in &f.constants {
      self.constant(constant)?;
    }
    if format.bindings == BindingLayout::BeforeChildren {
      self.bindings(f)?;
    }
    self.int(f.children.len() as u64)?;
    for child in &f.children {
      self.function(child)?;
    }
    if format.bindings == BindingLayout::AfterChildren {
      self.bindings(f)?;
    }
    if format.source == SourcePosition::Debug {
      self.string(&f.source)?;
    }
    self.lines(f)?;
    self.int(f.locals.len() as u64)?;
    for (name, start, end) in &f.locals {
      self.string(name)?;
      self.int(*start)?;
      self.int(*end)?;
    }
    self.int(f.upvalues.len() as u64)?;
    for name in &f.upvalues {
      self.string(name)?;
    }
    Ok(())
  }
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::*;
  use crate::listing::listing;

  #[test]
  fn independent_big_endian_fixture_preserves_integral_constant() -> Result<()> {
    // 16-bit counts, 64-bit string lengths, 64-bit signed lua_Number.
    let mut bytes = b"\x1bLua\x51\x00\x00\x02\x08\x04\x08\x01".to_vec();
    bytes.extend([0; 12]); // inherited source and both line numbers
    bytes.extend([0, 0, 2, 2, 0, 1, 0, 128, 0, 30, 0, 1, 3]);
    bytes.extend(i64::MIN.to_be_bytes());
    bytes.extend([0; 8]);
    let chunk = Chunk::decode(&bytes)?;
    assert_eq!(chunk.encode(chunk.layout)?, bytes);
    let mut text = Vec::new();
    listing(&chunk, None, &mut text)?;
    assert!(String::from_utf8(text)
      .unwrap()
      .contains("-9223372036854775808"));
    for end in 0..bytes.len() {
      assert!(Chunk::decode(&bytes[..end]).is_err());
    }
    bytes[28..30].fill(255);
    assert!(Chunk::decode(&bytes).is_err());
    Ok(())
  }
}
