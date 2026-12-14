//! The chunk header records the producer's scalar widths and number model.
use super::{Reader, Writer, LUA};
use anyhow::{bail, ensure, Context, Result};

const DATA: &[u8; 6] = b"\x19\x93\r\n\x1a\n";
const CHECK_INTEGER: u64 = 0x5678;

/// Binary dialect recorded in the chunk. Patch releases share this marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LuaVersion {
  Lua51 = 0x51,
  Lua52 = 0x52,
  Lua53 = 0x53,
}

impl std::fmt::Display for LuaVersion {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(match self {
      Self::Lua51 => "5.1",
      Self::Lua52 => "5.2",
      Self::Lua53 => "5.3",
    })
  }
}

/// The reader and writer share this description of the serialized structure.
/// Scalar widths and byte order still come from the individual chunk.
#[derive(Clone, Copy)]
pub(super) struct ChunkFormat {
  header: Header,
  pub bindings: BindingLayout,
  pub source: SourcePosition,
  pub strings: StringLayout,
  pub long_string_tag: bool,
  pub main_upvalue_count: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Header {
  Flags,
  FlagsWithTail,
  NumericMarkers,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BindingLayout {
  Inline,
  BeforeChildren,
  AfterChildren,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SourcePosition {
  Start,
  Debug,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StringLayout {
  Terminated,
  Compact,
}

impl LuaVersion {
  pub(super) const fn format(self) -> ChunkFormat {
    match self {
      Self::Lua51 => ChunkFormat {
        header: Header::Flags,
        bindings: BindingLayout::Inline,
        source: SourcePosition::Start,
        strings: StringLayout::Terminated,
        long_string_tag: false,
        main_upvalue_count: false,
      },
      Self::Lua52 => ChunkFormat {
        header: Header::FlagsWithTail,
        bindings: BindingLayout::AfterChildren,
        source: SourcePosition::Debug,
        strings: StringLayout::Terminated,
        long_string_tag: false,
        main_upvalue_count: false,
      },
      Self::Lua53 => ChunkFormat {
        header: Header::NumericMarkers,
        bindings: BindingLayout::BeforeChildren,
        source: SourcePosition::Start,
        strings: StringLayout::Compact,
        long_string_tag: true,
        main_upvalue_count: true,
      },
    }
  }

  pub(crate) fn has_bindings(self) -> bool {
    self.format().bindings != BindingLayout::Inline
  }
}

/// Scalar widths in bytes. The C int used for counts is independent of
/// the integer type Lua 5.3 uses for arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
  pub little_endian: bool,
  pub int: u8,
  pub size_t: u8,
  pub instruction: u8,
  /// Width of lua_Number.
  pub number: u8,
  /// Whether lua_Number is integral in this Lua 5.1 or 5.2 build.
  pub integral: bool,
  /// Width of lua_Integer in Lua 5.3. Absent in earlier chunk headers.
  pub integer: Option<u8>,
}

impl Layout {
  pub fn parse(input: &[u8]) -> Result<Self> {
    Ok(Reader::from_header(input)?.layout)
  }

  /// Re-encoding may change endianness and count widths without changing
  /// the representation of numbers used by the program.
  pub fn same_number_model(self, other: Self) -> bool {
    self.number == other.number && self.integral == other.integral && self.integer == other.integer
  }

  fn validate(self, version: LuaVersion) -> Result<()> {
    ensure!(
      [2, 4, 8].contains(&self.int) && [2, 4, 8].contains(&self.size_t),
      "unsupported int/size_t widths {}/{}",
      self.int,
      self.size_t
    );
    ensure!(
      matches!(self.instruction, 4 | 8),
      "unsupported instruction width {}",
      self.instruction
    );
    ensure!(
      matches!(self.number, 4 | 8) || self.integral && matches!(self.number, 1 | 2),
      "unsupported number width {}",
      self.number
    );
    match version.format().header {
      Header::Flags | Header::FlagsWithTail => ensure!(
        self.integer.is_none(),
        "Lua {version} has no separate integer width"
      ),
      Header::NumericMarkers => ensure!(
        !self.integral && matches!(self.integer, Some(4 | 8)),
        "invalid Lua {version} numeric layout"
      ),
    }
    Ok(())
  }

  fn check_number(self) -> u64 {
    if self.number == 4 {
      u64::from(370.5f32.to_bits())
    } else {
      370.5f64.to_bits()
    }
  }
}

impl<'a> Reader<'a> {
  pub(super) fn from_header(input: &'a [u8]) -> Result<Self> {
    ensure!(input.starts_with(LUA), "missing Lua signature");
    let h = input.get(4..12).context("truncated Lua header")?;
    let version = match (h[0], h[1]) {
      (0x51, 0) => LuaVersion::Lua51,
      (0x52, 0) => LuaVersion::Lua52,
      (0x53, 0) => LuaVersion::Lua53,
      _ => bail!("unsupported Lua version/format {:02x}/{}", h[0], h[1]),
    };
    let header = version.format().header;
    let (layout, offset) = if header == Header::NumericMarkers {
      ensure!(&h[2..] == DATA, "invalid Lua {version} header data");
      let sizes = input
        .get(12..17)
        .with_context(|| format!("truncated Lua {version} widths"))?;
      // LUAC_INT has a nonzero low byte and a zero high byte at either
      // supported width. Validate its entire value below.
      (
        Layout {
          little_endian: input.get(17) == Some(&(CHECK_INTEGER as u8)),
          int: sizes[0],
          size_t: sizes[1],
          instruction: sizes[2],
          integer: Some(sizes[3]),
          number: sizes[4],
          integral: false,
        },
        17,
      )
    } else {
      ensure!(h[2] <= 1 && h[7] <= 1, "invalid Lua header flags");
      (
        Layout {
          little_endian: h[2] == 1,
          int: h[3],
          size_t: h[4],
          instruction: h[5],
          integer: None,
          number: h[6],
          integral: h[7] == 1,
        },
        12,
      )
    };
    layout.validate(version)?;
    let mut reader = Self {
      data: &input[offset..],
      layout,
      version,
    };
    if header == Header::FlagsWithTail {
      ensure!(
        reader.take(DATA.len())? == DATA,
        "invalid Lua {version} header tail"
      );
    }
    if let Some(width) = layout.integer {
      ensure!(
        reader.unsigned(width)? == CHECK_INTEGER,
        "invalid Lua {version} integer marker"
      );
      ensure!(
        reader.unsigned(layout.number)? == layout.check_number(),
        "invalid Lua {version} number marker"
      );
    }
    Ok(reader)
  }
}

impl Writer {
  pub(super) fn with_header(layout: Layout, version: LuaVersion) -> Result<Self> {
    layout.validate(version)?;
    let mut writer = Self {
      data: LUA.to_vec(),
      layout,
      version,
    };
    writer.data.extend([version as u8, 0]);
    if let Some(width) = layout.integer {
      writer.data.extend_from_slice(DATA);
      writer.data.extend([
        layout.int,
        layout.size_t,
        layout.instruction,
        width,
        layout.number,
      ]);
      writer.unsigned(width, CHECK_INTEGER)?;
      writer.unsigned(layout.number, layout.check_number())?;
    } else {
      writer.data.extend([
        layout.little_endian as u8,
        layout.int,
        layout.size_t,
        layout.instruction,
        layout.number,
        layout.integral as u8,
      ]);
      if version.format().header == Header::FlagsWithTail {
        writer.data.extend_from_slice(DATA);
      }
    }
    Ok(writer)
  }
}
