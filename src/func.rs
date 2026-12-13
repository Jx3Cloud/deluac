use anyhow::{bail, ensure, Context, Result};

pub(crate) mod boolean;
mod references;

pub const LUA: &[u8; 4] = b"\x1bLua";

mod layout;
pub use layout::{Layout, LuaVersion};

pub struct Chunk {
  pub layout: Layout,
  pub main: Function,
}

/// A Lua 5.2 or 5.3 closure captures a stack slot or an enclosing upvalue.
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
  pub locals: Vec<(Vec<u8>, u64, u64)>,
  pub upvalues: Vec<Vec<u8>>,
  /// Executable bindings survive debug stripping. Lua 5.1 places them in
  /// the enclosing CLOSURE instruction instead.
  pub bindings: Option<Vec<UpvalueBinding>>,
}

impl Function {
  pub fn version(&self) -> LuaVersion {
    self.version
  }

  // Lua 5.3 initializes the first upvalue on load even for a dumped
  // function with multiple upvalues. Lua 5.2 only does so for one.
  pub(crate) fn environment_slot(&self) -> Option<usize> {
    match self.version {
      LuaVersion::Lua52 if self.signature[0] == 1 => Some(0),
      LuaVersion::Lua53 if self.signature[0] > 0 => Some(0),
      _ => None,
    }
  }

  // Fixed arguments and the legacy Lua 5.1 arg table arrive initialized.
  // A reserved but uninitialized compatibility slot starts out nil.
  pub(crate) fn incoming_registers(&self) -> usize {
    usize::from(self.signature[1]) + usize::from(self.signature[2] & 4 != 0)
  }

  // The Lua 5.1 compiler reserves the legacy arg slot even when using
  // ... clears the flag that would create the table. The normalized
  // Lua 5.2 and 5.3 vararg flags never set the compatibility bit.
  pub(crate) fn argument_slots(&self) -> usize {
    usize::from(self.signature[1]) + usize::from(self.signature[2] & 1)
  }

  pub(crate) fn same_prototype_code(&self, other: &Self) -> bool {
    self.version == other.version
      && self.signature == other.signature
      && self.bindings == other.bindings
      && self.code == other.code
      && self.constants == other.constants
      && self.children.len() == other.children.len()
  }

  pub(super) fn initial_write_base(&self, pc: usize) -> Option<usize> {
    let (op, a, ..) = crate::bytecode::fields(*self.code.get(pc)?);
    // An eligible entry instruction writes at A or above. Earlier slots
    // can hold locals initialized to nil by the VM on function entry.
    (self.signature[2] & 4 == 0
      && (matches!(op, 0..=6 | 10 | 11 | 37) || crate::bytecode::is_operator(op)))
    .then_some(a)
  }

  /// Compare executable instructions while allowing a differing suffix that
  /// control flow cannot reach. Callers must also compare Lua number models.
  pub fn differs_only_after_last_reachable_instruction(&self, other: &Self) -> bool {
    self.version == other.version
      && self.signature == other.signature
      && self.bindings == other.bindings
      && self.constants == other.constants
      && self.children.len() == other.children.len()
      && (self.code == other.code
        || self.version() == LuaVersion::Lua51
          && crate::bytecode::InstructionGraph::new(self).stays_in_prefix(
            self
              .code
              .iter()
              .zip(&other.code)
              .take_while(|(a, b)| a == b)
              .count(),
          ))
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
  /// Signed lua_Integer value in a Lua 5.3 chunk.
  Integer(i64),
  /// A string including its terminating zero, also for Lua 5.3 short strings.
  String(Vec<u8>),
  /// Lua 5.3 writes a distinct tag for long strings. Its threshold is a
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
  pub(crate) fn is_truthy_literal(&self) -> bool {
    self.is_number() || self.as_string().is_some()
  }

  pub(crate) fn is_number(&self) -> bool {
    matches!(self, Self::Integer(_) | Self::Number(_))
  }
}

struct Reader<'a> {
  data: &'a [u8],
  layout: Layout,
  version: LuaVersion,
}

impl<'a> Reader<'a> {
  fn take(&mut self, n: usize) -> Result<&'a [u8]> {
    let (head, tail) = self.data.split_at_checked(n).context("truncated chunk")?;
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
    let n = self.unsigned(width)?;
    ensure!(n >> (width * 8 - 1) == 0, "negative Lua int in chunk");
    Ok(n)
  }

  fn string(&mut self) -> Result<Vec<u8>> {
    if self.version == LuaVersion::Lua53 {
      let size = match self.byte()? {
        0 => return Ok(Vec::new()),
        0xff => {
          let size = self.unsigned(self.layout.size_t)?;
          ensure!(size >= 0xff, "invalid extended Lua string length");
          size
        }
        n => u64::from(n),
      };
      // The prefix counts a terminator which is absent on the wire.
      let mut bytes = self.take((size - 1).try_into()?)?.to_vec();
      bytes.push(0);
      return Ok(bytes);
    }
    let n = self.unsigned(self.layout.size_t)?;
    let data = self.take(n.try_into()?)?;
    ensure!(
      data.is_empty() || data.last() == Some(&0),
      "unterminated Lua string"
    );
    Ok(data.to_vec())
  }

  fn list<T>(&mut self, mut read: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
    let n = self.int()?;
    ensure!(n <= self.data.len() as u64, "invalid Lua vector count {n}");
    // Grow with the elements actually decoded.
    let mut values = Vec::new();
    for _ in 0..n {
      values.push(read(self)?);
    }
    Ok(values)
  }

  fn bindings(&mut self) -> Result<Vec<UpvalueBinding>> {
    self.list(|r| {
      Ok(match r.byte()? {
        0 => UpvalueBinding::Outer(r.byte()?),
        1 => UpvalueBinding::Stack(r.byte()?),
        _ => bail!("invalid upvalue binding"),
      })
    })
  }

  fn function(&mut self, depth: usize) -> Result<Function> {
    ensure!(depth < 200, "excessive Lua prototype nesting");
    let lua51 = self.version == LuaVersion::Lua51;
    let lua53 = self.version == LuaVersion::Lua53;
    let mut source = if self.version == LuaVersion::Lua52 {
      Vec::new()
    } else {
      self.string()?
    };
    let first_line = self.int()?;
    let last_line = self.int()?;
    let mut signature = [0; 4];
    let start = usize::from(!lua51);
    signature[start..].copy_from_slice(self.take(4 - start)?);
    let code = self.list(|r| Ok(r.unsigned(r.layout.instruction)?.try_into()?))?;
    let constants = self.list(|r| {
      Ok(match r.byte()? {
        0 => Constant::Nil,
        1 => Constant::Bool(r.byte()? != 0),
        3 => Constant::Number(r.unsigned(r.layout.number)?),
        19 if lua53 => {
          let width = r.layout.integer.context("missing integer width")?;
          let shift = 64 - 8 * width;
          Constant::Integer(((r.unsigned(width)? << shift) as i64) >> shift)
        }
        tag @ (4 | 20) if tag == 4 || lua53 => {
          let s = r.string()?;
          ensure!(!s.is_empty(), "null string constant");
          if tag == 4 {
            Constant::String(s)
          } else {
            Constant::LongString(s)
          }
        }
        t => bail!("unknown constant type {t}"),
      })
    })?;
    // The 5.3 format moved the bindings before the nested prototypes.
    let mut bindings = lua53.then(|| self.bindings()).transpose()?;
    let children = self.list(|r| r.function(depth + 1))?;
    if self.version == LuaVersion::Lua52 {
      bindings = Some(self.bindings()?);
      source = self.string()?;
    }
    if let Some(bindings) = &bindings {
      signature[0] = bindings.len().try_into().context("too many upvalues")?;
    }
    let lines = self.list(Self::int)?;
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
      locals,
      upvalues,
      bindings,
    })
  }
}

impl Chunk {
  pub fn version(&self) -> LuaVersion {
    self.main.version()
  }

  pub fn decode(input: &[u8]) -> Result<Self> {
    let mut reader = Reader::from_header(input)?;
    let main_upvalues = (reader.version == LuaVersion::Lua53)
      .then(|| reader.byte())
      .transpose()?;
    let main = reader
      .function(0)
      .with_context(|| format!("decoding Lua at byte {}", input.len() - reader.data.len()))?;
    ensure!(
      reader.data.is_empty(),
      "{} trailing bytes in Lua chunk",
      reader.data.len()
    );
    ensure!(
      main_upvalues.is_none_or(|n| n == main.signature[0]),
      "inconsistent main upvalue count"
    );
    Ok(Self {
      layout: reader.layout,
      main,
    })
  }

  /// Serialize for an explicitly supplied Lua VM layout. Never derive field
  /// sizes from Rust types. Different arithmetic models need a matching VM.
  pub fn encode(&self, target: Layout) -> Result<Vec<u8>> {
    let mut writer = Writer::with_header(target, self.version())?;
    ensure!(
      self.layout.same_number_model(target),
      "Lua number model differs: chunk {:?}, VM {:?}",
      self.layout,
      target
    );
    if self.version() == LuaVersion::Lua53 {
      writer.data.push(self.main.signature[0]);
    }
    writer.function(&self.main)?;
    Ok(writer.data)
  }
}

struct Writer {
  data: Vec<u8>,
  layout: Layout,
  version: LuaVersion,
}
impl Writer {
  fn unsigned(&mut self, width: u8, n: u64) -> Result<()> {
    ensure!(
      width == 8 || n < (1u64 << (8 * width)),
      "{n} exceeds target width {width}"
    );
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
    ensure!(
      n >> (8 * width - 1) == 0,
      "{n} exceeds target signed int width {width}"
    );
    self.unsigned(width, n)
  }

  fn string(&mut self, bytes: &[u8]) -> Result<()> {
    ensure!(
      bytes.is_empty() || bytes.last() == Some(&0),
      "unterminated Lua string"
    );
    let compact = self.version == LuaVersion::Lua53;
    if compact && bytes.len() < 0xff {
      self.data.push(bytes.len() as u8);
    } else {
      if compact {
        self.data.push(0xff);
      }
      self.unsigned(self.layout.size_t, bytes.len() as u64)?;
    }
    let contents = if compact {
      bytes.strip_suffix(&[0]).unwrap_or(bytes)
    } else {
      bytes
    };
    self.data.extend_from_slice(contents);
    Ok(())
  }

  fn bindings(&mut self, f: &Function) -> Result<()> {
    let bindings = f
      .bindings
      .as_deref()
      .context("missing prototype bindings")?;
    ensure!(
      bindings.len() == usize::from(f.signature[0]),
      "inconsistent upvalue count"
    );
    self.int(bindings.len() as u64)?;
    for binding in bindings {
      self.data.extend(match *binding {
        UpvalueBinding::Outer(index) => [0, index],
        UpvalueBinding::Stack(index) => [1, index],
      });
    }
    Ok(())
  }

  fn function(&mut self, f: &Function) -> Result<()> {
    ensure!(f.version() == self.version, "mixed Lua prototype versions");
    ensure!(
      f.bindings.is_some() == self.version.has_bindings(),
      "inconsistent prototype bindings for Lua {}",
      self.version
    );
    if self.version != LuaVersion::Lua52 {
      self.string(&f.source)?;
    }
    self.int(f.first_line)?;
    self.int(f.last_line)?;
    self
      .data
      .extend_from_slice(&f.signature[usize::from(f.bindings.is_some())..]);
    self.int(f.code.len() as u64)?;
    for &word in &f.code {
      self.unsigned(self.layout.instruction, u64::from(word))?;
    }
    self.int(f.constants.len() as u64)?;
    for constant in &f.constants {
      match constant {
        Constant::Nil => self.data.push(0),
        Constant::Bool(b) => self.data.extend_from_slice(&[1, *b as u8]),
        Constant::Number(bits) => {
          self.data.push(3);
          self.unsigned(self.layout.number, *bits)?;
        }
        Constant::Integer(value) => {
          let width = self
            .layout
            .integer
            .context("integer constant requires Lua 5.3")?;
          self.data.push(19);
          let bits = if width == 4 {
            u64::from(
              i32::try_from(*value).context("integer constant exceeds target width")? as u32,
            )
          } else {
            *value as u64
          };
          self.unsigned(width, bits)?;
        }
        Constant::String(s) | Constant::LongString(s) => {
          ensure!(!s.is_empty(), "null string constant");
          let long = matches!(constant, Constant::LongString(_));
          ensure!(
            !long || self.version == LuaVersion::Lua53,
            "long string tag requires Lua 5.3"
          );
          self.data.push(if long { 20 } else { 4 });
          self.string(s)?;
        }
      }
    }
    if self.version == LuaVersion::Lua53 {
      self.bindings(f)?;
    }
    self.int(f.children.len() as u64)?;
    for child in &f.children {
      self.function(child)?;
    }
    if self.version == LuaVersion::Lua52 {
      self.bindings(f)?;
      self.string(&f.source)?;
    }
    self.int(f.lines.len() as u64)?;
    for &line in &f.lines {
      self.int(line)?;
    }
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

#[cfg(test)]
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
    assert!(String::from_utf8(text)?.contains("-9223372036854775808"));
    for end in 0..bytes.len() {
      assert!(Chunk::decode(&bytes[..end]).is_err());
    }
    bytes[28..30].fill(255);
    assert!(Chunk::decode(&bytes).is_err());
    Ok(())
  }
}
