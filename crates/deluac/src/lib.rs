#![doc = include_str!("../README.md")]

pub use deluac_core::{self as core, func, listing, Chunk, Constant, Function, Layout, LuaVersion};

#[cfg(feature = "decompiler")]
pub use deluac_decompiler::{
  self as decompiler, exports, reconstruct, render_source, source, OptimizationLevel,
};

#[cfg(feature = "vm")]
pub use deluac_vm as vm;

/// Decode a binary chunk and return Lua source without a verification header.
///
/// Uses the default string encoding and round-trip optimization. No Lua code
/// runs. For a decoded [Chunk], use [render_source] to write directly to a
/// buffer or [source::render_source_with_encoding] to select the encodings.
#[cfg(feature = "decompiler")]
pub fn decompile(bytes: &[u8]) -> decompiler::Result<Vec<u8>> {
  let chunk = Chunk::decode(bytes)?;
  let mut output = Vec::new();
  render_source(&chunk, &mut output, OptimizationLevel::Roundtrip)?;
  Ok(output)
}
