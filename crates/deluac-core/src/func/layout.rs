//! The chunk header records the producer's scalar widths and number model.
use super::{Reader, Writer, LUA};
use crate::{Error, Result};

const DATA: &[u8; 6] = b"\x19\x93\r\n\x1a\n";
const CHECK_INTEGER: u64 = 0x5678;

/// Binary dialect recorded in the chunk. Patch releases share this marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LuaVersion {
  Lua51 = 0x51,
  Lua52 = 0x52,
  Lua53 = 0x53,
  Lua54 = 0x54,
  Lua55 = 0x55,
}

impl std::fmt::Display for LuaVersion {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(match self {
      Self::Lua51 => "5.1",
      Self::Lua52 => "5.2",
      Self::Lua53 => "5.3",
      Self::Lua54 => "5.4",
      Self::Lua55 => "5.5",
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
  pub constants: ConstantLayout,
  pub lines: LineLayout,
  pub upvalue_kinds: bool,
  pub aligned_arrays: bool,
  pub main_upvalue_count: bool,
  pub counts: Counts,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Header {
  Flags,
  FlagsWithTail,
  NumericMarkers,
  CompactMarkers,
  InterleavedMarkers,
}

/// Both variable-length formats put the most significant group first.
/// Lua 5.4 marks the last group, Lua 5.5 marks each preceding group.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Counts {
  Fixed,
  FinalBit,
  ContinuationBit,
}

// Type tags, integer encoding and line tables change independently
// of the header markers and count encoding.
#[derive(Clone, Copy)]
pub(super) struct ConstantLayout {
  pub number_tag: u8,
  pub integer_tag: Option<u8>,
  pub long_strings: bool,
  pub boolean_tags: bool,
  pub zigzag: bool,
}

impl ConstantLayout {
  const LEGACY: Self = Self {
    number_tag: 3,
    integer_tag: None,
    long_strings: false,
    boolean_tags: false,
    zigzag: false,
  };
  const DUAL: Self = Self {
    integer_tag: Some(19),
    long_strings: true,
    ..Self::LEGACY
  };
  const TAGGED: Self = Self {
    number_tag: 19,
    integer_tag: Some(3),
    boolean_tags: true,
    ..Self::DUAL
  };
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LineLayout {
  Full,
  Deltas,
  DeltasWithFixedAnchors,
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
  Variable,
  Shared,
}

impl LuaVersion {
  /// Identify a standard binary chunk from its signature, version and format.
  /// This works even for disabled dialects. It does not validate the rest of the chunk.
  pub fn detect(input: &[u8]) -> Result<Self> {
    if !input.starts_with(LUA) {
      return Err(Error::MissingSignature);
    }
    let header = input.get(4..6).ok_or(Error::TruncatedHeader)?;
    Ok(match (header[0], header[1]) {
      (0x51, 0) => Self::Lua51,
      (0x52, 0) => Self::Lua52,
      (0x53, 0) => Self::Lua53,
      (0x54, 0) => Self::Lua54,
      (0x55, 0) => Self::Lua55,
      (version, format) => return Err(Error::UnsupportedFormat { version, format }),
    })
  }

  /// The loader initializes the sole upvalue in 5.2 and the first one in 5.3+.
  /// Lua 5.1 stores the environment on the closure itself.
  pub const fn main_environment(self, upvalues: u8) -> Option<usize> {
    match self {
      Self::Lua52 if upvalues == 1 => Some(0),
      Self::Lua53 | Self::Lua54 | Self::Lua55 if upvalues > 0 => Some(0),
      _ => None,
    }
  }

  /// Bytecode dialects supported by this build, in version order.
  pub const ENABLED: &'static [Self] = &[
    #[cfg(feature = "lua51")]
    Self::Lua51,
    #[cfg(feature = "lua52")]
    Self::Lua52,
    #[cfg(feature = "lua53")]
    Self::Lua53,
    #[cfg(feature = "lua54")]
    Self::Lua54,
    #[cfg(feature = "lua55")]
    Self::Lua55,
  ];

  /// Whether this build supports the dialect. All enum variants are always available.
  pub fn is_enabled(self) -> bool {
    Self::ENABLED.contains(&self)
  }

  pub fn require_enabled(self) -> Result<()> {
    if self.is_enabled() {
      Ok(())
    } else {
      Err(Error::VersionDisabled(self))
    }
  }

  pub(super) const fn format(self) -> ChunkFormat {
    match self {
      Self::Lua51 => ChunkFormat {
        header: Header::Flags,
        bindings: BindingLayout::Inline,
        source: SourcePosition::Start,
        strings: StringLayout::Terminated,
        constants: ConstantLayout::LEGACY,
        lines: LineLayout::Full,
        upvalue_kinds: false,
        aligned_arrays: false,
        main_upvalue_count: false,
        counts: Counts::Fixed,
      },
      Self::Lua52 => ChunkFormat {
        header: Header::FlagsWithTail,
        bindings: BindingLayout::AfterChildren,
        source: SourcePosition::Debug,
        ..Self::Lua51.format()
      },
      Self::Lua53 => ChunkFormat {
        header: Header::NumericMarkers,
        bindings: BindingLayout::BeforeChildren,
        source: SourcePosition::Start,
        strings: StringLayout::Compact,
        constants: ConstantLayout::DUAL,
        main_upvalue_count: true,
        ..Self::Lua51.format()
      },
      Self::Lua54 => ChunkFormat {
        header: Header::CompactMarkers,
        counts: Counts::FinalBit,
        strings: StringLayout::Variable,
        constants: ConstantLayout::TAGGED,
        lines: LineLayout::Deltas,
        upvalue_kinds: true,
        ..Self::Lua53.format()
      },
      Self::Lua55 => ChunkFormat {
        header: Header::InterleavedMarkers,
        counts: Counts::ContinuationBit,
        strings: StringLayout::Shared,
        constants: ConstantLayout {
          zigzag: true,
          ..ConstantLayout::TAGGED
        },
        lines: LineLayout::DeltasWithFixedAnchors,
        aligned_arrays: true,
        source: SourcePosition::Debug,
        ..Self::Lua54.format()
      },
    }
  }

  /// Whether closure bindings live in the child prototype instead of inline words.
  pub fn has_bindings(self) -> bool {
    self.format().bindings != BindingLayout::Inline
  }
}

/// Scalar widths in bytes. The C int used for counts is independent of
/// the integer used for arithmetic. Variable-length formats omit size_t
/// (represented here by 8), and Lua 5.4 omits int (represented by 4).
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
  /// Width of lua_Integer from Lua 5.3 onward.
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
    if !matches!(self.int, 2 | 4 | 8) || !matches!(self.size_t, 2 | 4 | 8) {
      return Err(Error::UnsupportedWidths {
        int: self.int,
        size_t: self.size_t,
      });
    }
    if !matches!(self.instruction, 4 | 8) {
      return Err(Error::UnsupportedWidth {
        field: "instruction",
        width: self.instruction,
      });
    }
    if !matches!(self.number, 4 | 8) && !(self.integral && matches!(self.number, 1 | 2)) {
      return Err(Error::UnsupportedWidth {
        field: "number",
        width: self.number,
      });
    }
    match version.format().header {
      Header::Flags | Header::FlagsWithTail if self.integer.is_some() => {
        Err(Error::UnexpectedIntegerWidth(version))
      }
      Header::NumericMarkers | Header::CompactMarkers | Header::InterleavedMarkers
        if self.integral || !matches!(self.integer, Some(4 | 8)) =>
      {
        Err(Error::InvalidHeader {
          version,
          field: "numeric layout",
        })
      }
      _ => Ok(()),
    }
  }

  // Lua 5.5 interleaves widths and test values. Signed test integers
  // are stored in two's complement, even though constants use zigzag.
  fn markers(self) -> [(u8, u64); 4] {
    let negative = |width| CHECK_INTEGER.wrapping_neg() & (u64::MAX >> (64 - 8 * width));
    let integer = self.integer.expect("validated separate integer type");
    [
      (self.int, negative(self.int)),
      (self.instruction, 0x1234_5678),
      (integer, negative(integer)),
      (self.number, self.check_number(true)),
    ]
  }

  fn check_number(self, negative: bool) -> u64 {
    let n = if negative { -370.5f64 } else { 370.5f64 };
    if self.number == 4 {
      u64::from((n as f32).to_bits())
    } else {
      n.to_bits()
    }
  }
}

impl<'a> Reader<'a> {
  pub(super) fn from_header(input: &'a [u8]) -> Result<Self> {
    let version = LuaVersion::detect(input)?;
    let h = input.get(4..12).ok_or(Error::TruncatedHeader)?;
    version.require_enabled()?;
    let header = version.format().header;
    if !matches!(header, Header::Flags | Header::FlagsWithTail) && &h[2..] != DATA {
      return Err(Error::InvalidHeader {
        version,
        field: "header data",
      });
    }
    let (layout, offset) = if header == Header::InterleavedMarkers {
      let int = *input.get(12).ok_or(Error::MissingWidth("int"))?;
      if !matches!(int, 2 | 4 | 8) {
        return Err(Error::InvalidHeader {
          version,
          field: "int width",
        });
      }
      let instruction_pos = 13 + int as usize;
      let instruction = *input
        .get(instruction_pos)
        .ok_or(Error::MissingWidth("instruction"))?;
      let integer_pos = instruction_pos + 1 + instruction as usize;
      let integer = *input
        .get(integer_pos)
        .ok_or(Error::MissingWidth("integer"))?;
      let number_pos = integer_pos + 1 + integer as usize;
      let number = *input.get(number_pos).ok_or(Error::MissingWidth("number"))?;
      (
        Layout {
          little_endian: input[13] == (-(CHECK_INTEGER as i64)) as u8,
          int,
          size_t: 8,
          instruction,
          integer: Some(integer),
          number,
          integral: false,
        },
        12,
      )
    } else if matches!(header, Header::NumericMarkers | Header::CompactMarkers) {
      let offset = if header == Header::CompactMarkers {
        15
      } else {
        17
      };
      let sizes = input
        .get(12..offset)
        .ok_or(Error::TruncatedWidths(version))?;
      // LUAC_INT has a nonzero low byte and a zero high byte at either
      // supported width. Validate its entire value below.
      (
        Layout {
          little_endian: input.get(offset) == Some(&(CHECK_INTEGER as u8)),
          int: if offset == 15 { 4 } else { sizes[0] },
          size_t: if offset == 15 { 8 } else { sizes[1] },
          instruction: input[offset - 3],
          integer: Some(input[offset - 2]),
          number: input[offset - 1],
          integral: false,
        },
        offset,
      )
    } else {
      if h[2] > 1 || h[7] > 1 {
        return Err(Error::InvalidHeaderFlags);
      }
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
      length: input.len(),
      strings: Vec::new(),
      layout,
      version,
    };
    if header == Header::FlagsWithTail && reader.take(DATA.len())? != DATA {
      return Err(Error::InvalidHeader {
        version,
        field: "header tail",
      });
    }
    if header == Header::InterleavedMarkers {
      for (width, value) in layout.markers() {
        if reader.byte()? != width || reader.unsigned(width)? != value {
          return Err(Error::InvalidHeader {
            version,
            field: "numeric marker",
          });
        }
      }
    } else if let Some(width) = layout.integer {
      if reader.unsigned(width)? != CHECK_INTEGER {
        return Err(Error::InvalidHeader {
          version,
          field: "integer marker",
        });
      }
      if reader.unsigned(layout.number)? != layout.check_number(false) {
        return Err(Error::InvalidHeader {
          version,
          field: "number marker",
        });
      }
    }
    Ok(reader)
  }
}

impl Writer {
  pub(super) fn with_header(layout: Layout, version: LuaVersion) -> Result<Self> {
    version.require_enabled()?;
    layout.validate(version)?;
    let mut writer = Self {
      data: LUA.to_vec(),
      strings: Default::default(),
      layout,
      version,
    };
    writer.data.extend([version as u8, 0]);
    if let Some(width) = layout.integer {
      writer.data.extend_from_slice(DATA);
      if version.format().header == Header::InterleavedMarkers {
        for (size, value) in layout.markers() {
          writer.data.push(size);
          writer.unsigned(size, value)?;
        }
      } else {
        if version.format().header == Header::NumericMarkers {
          writer.data.extend([layout.int, layout.size_t]);
        }
        writer
          .data
          .extend([layout.instruction, width, layout.number]);
        writer.unsigned(width, CHECK_INTEGER)?;
        writer.unsigned(layout.number, layout.check_number(false))?;
      }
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
