use deluac_core::{bytecode::BlockError, LuaVersion};

/// The result of reconstructing or writing Lua source.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors from the bytecode front end, source renderer and output writer.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
  #[error(transparent)]
  Bytecode(#[from] deluac_core::Error),
  #[error("Lua {0} decompilation is disabled. Rebuild deluac-decompiler with --features lua{feature:x}", feature = *.0 as u8)]
  VersionDisabled(LuaVersion),
  #[error("verification compiler produced Lua {actual}, expected Lua {expected}")]
  VersionMismatch {
    expected: LuaVersion,
    actual: LuaVersion,
  },
  #[error("prototype {0} does not exist in this chunk")]
  MissingPrototype(usize),
  #[error("indent width must be at most 64 spaces")]
  InvalidIndentWidth,
  #[error("unknown or unsupported encoding {0:?}")]
  UnknownEncoding(String),
  #[error("{0} cannot encode Lua source because it is not ASCII-compatible")]
  IncompatibleEncoding(&'static str),
  #[error("cannot encode reconstructed Lua source as {0}")]
  UnrepresentableSource(&'static str),
  #[error(transparent)]
  Io(#[from] std::io::Error),
  #[error(transparent)]
  Format(#[from] std::fmt::Error),
  #[error(transparent)]
  Utf8(#[from] std::str::Utf8Error),

  #[error("invalid LOADNIL range at {pc}")]
  InvalidLoadNilRange { pc: usize },
  #[error("invalid CONCAT range at {pc}")]
  InvalidConcatRange { pc: usize },
  #[error("invalid jump at {pc}")]
  InvalidJumpOffset { pc: usize },
  #[error("invalid repeat back edge at {pc}")]
  InvalidRepeatEdge { pc: usize },
  #[error("missing jump test at {pc}")]
  MissingJumpTest { pc: usize },
  #[error("unexpected payload at {pc}")]
  UnexpectedPayload { pc: usize },
  #[error("unpaired TFORLOOP at {pc}")]
  UnpairedIteratorLoop { pc: usize },
  #[error("unpaired TFORCALL at {pc}")]
  UnpairedIteratorCall { pc: usize },
  #[error("TFORPREP has no matching TFORCALL at {pc}")]
  UnpairedIteratorPrep { pc: usize },
  #[error("invalid NEWTABLE hash size at {pc}")]
  InvalidHashSize { pc: usize },
  #[error("unexpected nonzero NEWTABLE payload at {pc}")]
  UnexpectedTablePayload { pc: usize },
  #[error("table size overflow at {pc}")]
  TableSizeOverflow { pc: usize },
  #[error("SETLIST index overflow at {pc}")]
  SetListOverflow { pc: usize },
  #[error("expected binary operator at {pc}")]
  ExpectedBinaryOperator { pc: usize },
  #[error("missing arithmetic metamethod at {pc}")]
  MissingMetamethod { pc: usize },
  #[error("unpaired arithmetic metamethod at {pc}")]
  UnpairedMetamethod { pc: usize },
  #[error("inconsistent arithmetic metamethod at {pc}")]
  InconsistentMetamethod { pc: usize },
  #[error("inconsistent MMBINI at {pc}")]
  InconsistentImmediateOperand { pc: usize },
  #[error("inconsistent MMBINK at {pc}")]
  InconsistentConstantOperand { pc: usize },
  #[error("inconsistent MMBIN at {pc}")]
  InconsistentRegisterOperand { pc: usize },
  #[error("expanded jump out of range")]
  JumpOverflow { at: usize, target: usize },
  #[error("jump outside code or into payload")]
  InvalidJumpTarget { target: usize },
  #[error("unknown Lua child prototype")]
  UnknownChild(usize),
  #[error("missing closure bindings")]
  MissingBindings(usize),
  #[error("invalid closure binding")]
  InvalidBinding(usize),

  #[error("invalid IR register")]
  InvalidRegister(usize),
  #[error("invalid iterator registers")]
  InvalidIterator(std::ops::Range<usize>),
  #[error("unknown global")]
  UnknownGlobal(usize),
  #[error("invalid closure capture")]
  InvalidCapture(usize),
  #[error("invalid IR upvalue")]
  InvalidUpvalue(usize),
  #[error("invalid constant")]
  InvalidConstant(usize),
  #[error("missing structured body")]
  MissingBody,
  #[error("empty shared continuation setup")]
  EmptyContinuation,
  #[error("invalid declared global name")]
  InvalidGlobalDeclaration,
  #[error("missing attributed local")]
  MissingAttributedLocal(usize),

  #[error("unknown constant K{index} in {prototype}")]
  UnknownConstant { prototype: String, index: usize },
  #[error("expected string global K{index} in {prototype}")]
  ExpectedGlobalString { prototype: String, index: usize },
  #[error("invalid jump at {prototype}:{pc}")]
  InvalidJump { prototype: String, pc: usize },
  #[error("invalid branch at {prototype}:{pc}")]
  InvalidBranch { prototype: String, pc: usize },
  #[error("branch outside prototype")]
  BranchOutsidePrototype,
  #[error("decode block in {prototype} starting at {start}")]
  Block {
    prototype: String,
    start: usize,
    #[source]
    source: BlockError,
  },
  #[error("decode closure binding at {prototype}:{pc}")]
  Closure {
    prototype: String,
    pc: usize,
    #[source]
    source: BlockError,
  },
}

/// Round-trip search keeps the caller's compiler error type intact.
/// Only failure to compile the initial source aborts the search.
#[derive(Debug, thiserror::Error)]
pub enum SolveError<E> {
  #[error(transparent)]
  Decompile(#[from] Error),
  #[error("verification compiler failed")]
  Compiler(#[source] E),
}
