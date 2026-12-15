use crate::{Layout, LuaVersion};

/// The result of reading, writing or inspecting a Lua chunk.
pub type Result<T> = std::result::Result<T, Error>;

/// Bytecode and disassembly errors. Byte offsets and program counters are zero-based.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
  #[error("missing Lua signature")]
  MissingSignature,
  #[error("truncated Lua header")]
  TruncatedHeader,
  #[error("unsupported Lua version/format {version:02x}/{format}")]
  UnsupportedFormat { version: u8, format: u8 },
  #[error("Lua {0} support is disabled in this build. Rebuild with --features lua{feature:x}", feature = *.0 as u8)]
  VersionDisabled(LuaVersion),
  #[error("invalid Lua header flags")]
  InvalidHeaderFlags,
  #[error("invalid Lua {version} {field}")]
  InvalidHeader {
    version: LuaVersion,
    field: &'static str,
  },
  #[error("truncated Lua {0} widths")]
  TruncatedWidths(LuaVersion),
  #[error("missing {0} width")]
  MissingWidth(&'static str),
  #[error("unsupported int/size_t widths {int}/{size_t}")]
  UnsupportedWidths { int: u8, size_t: u8 },
  #[error("unsupported {field} width {width}")]
  UnsupportedWidth { field: &'static str, width: u8 },
  #[error("Lua {0} has no separate integer width")]
  UnexpectedIntegerWidth(LuaVersion),
  #[error("Lua number model differs: chunk {chunk:?}, VM {target:?}")]
  NumberModelMismatch { chunk: Layout, target: Layout },
  #[error("{value} exceeds target width {width}")]
  UnsignedOverflow { value: u64, width: u8 },
  #[error("{value} exceeds target signed int width {width}")]
  SignedOverflow { value: u64, width: u8 },

  /// A failure while decoding the main prototype or one of its children.
  #[error("decoding Lua at byte {offset}")]
  Decode {
    offset: usize,
    #[source]
    source: Box<Error>,
  },
  #[error("truncated chunk")]
  TruncatedChunk,
  #[error("{0} trailing bytes in Lua chunk")]
  TrailingBytes(usize),
  #[error(transparent)]
  IntegerConversion(#[from] std::num::TryFromIntError),
  #[error("negative Lua int in chunk")]
  NegativeInt,
  #[error("overflowing Lua variable-length integer")]
  VarintOverflow,
  #[error("noncanonical Lua variable-length integer")]
  NoncanonicalVarint,
  #[error("invalid Lua alignment padding")]
  InvalidPadding,
  #[error("invalid Lua vector count {0}")]
  InvalidVectorCount(u64),
  #[error("invalid extended Lua string length")]
  InvalidStringLength,
  #[error("invalid Lua string reference")]
  InvalidStringReference(usize),
  #[error("unterminated Lua string")]
  UnterminatedString,
  #[error("unknown constant type {0}")]
  UnknownConstantType(u8),
  #[error("null string constant")]
  NullStringConstant,
  #[error("integer constant requires Lua 5.3 or later")]
  UnsupportedIntegerConstant,
  #[error("integer constant exceeds target width")]
  IntegerConstantOverflow,
  #[error("long string tag requires Lua 5.3 or later")]
  UnsupportedLongString,

  #[error("excessive Lua prototype nesting")]
  ExcessiveNesting,
  #[error("mixed Lua prototype versions")]
  MixedVersions {
    parent: LuaVersion,
    child: LuaVersion,
  },
  #[error("invalid Lua {version} vararg flag {flag}")]
  InvalidVarargFlag { version: LuaVersion, flag: u8 },
  #[error("inconsistent main upvalue count")]
  MainUpvalueCount,
  #[error("too many upvalues")]
  TooManyUpvalues(usize),
  #[error("invalid upvalue binding")]
  InvalidUpvalueBinding(u8),
  #[error("missing prototype bindings")]
  MissingBindings,
  #[error("inconsistent prototype bindings for Lua {0}")]
  InconsistentBindings(LuaVersion),
  #[error("inconsistent upvalue count")]
  UpvalueCount,
  #[error("inconsistent upvalue kind count")]
  UpvalueKindCount,
  #[error("inconsistent Lua line info length")]
  LineInfoLength,
  #[error("invalid absolute line count")]
  InvalidLineCount,
  #[error("invalid absolute line position")]
  InvalidLinePosition,
  #[error("invalid line delta")]
  InvalidLineDelta,
  #[error("invalid source line")]
  InvalidSourceLine(u64),
  #[error("missing absolute line markers")]
  MissingLineMarkers,

  #[error("expected inline Lua 5.1 captures")]
  ExpectedInlineCaptures,
  #[error("expected a six-bit opcode")]
  ExpectedClassicOpcode,
  #[error("expected a seven-bit opcode")]
  ExpectedModernOpcode,
  #[error("unexpected Lua {version} opcode {opcode} at {pc}")]
  UnknownOpcode {
    version: LuaVersion,
    opcode: usize,
    pc: usize,
  },
  #[error("unexpected EXTRAARG at {pc}")]
  UnexpectedExtraArg { pc: usize },
  #[error("expected EXTRAARG at {pc}")]
  ExpectedExtraArg { pc: usize },
  #[error("missing EXTRAARG")]
  MissingExtraArg,
  #[error("missing SETLIST block")]
  MissingSetListBlock,
  #[error("unknown child prototype at {pc}")]
  UnknownChild { pc: usize, index: usize },
  #[error("missing CLOSURE binding")]
  MissingClosureBinding,
  #[error("invalid CLOSURE binding at {pc}")]
  InvalidClosureBinding { pc: usize },
  #[error("invalid global key constant")]
  InvalidGlobalKey(usize),
  #[error("invalid global name at {pc}")]
  InvalidGlobalName { pc: usize },

  #[error("decode instructions in {prototype}")]
  Listing {
    prototype: String,
    #[source]
    source: Box<Error>,
  },
  #[error("no function starts on the requested line")]
  MissingFunction { line: u64 },
  #[error(transparent)]
  Io(#[from] std::io::Error),
}
