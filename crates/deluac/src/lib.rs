#![doc = include_str!("../README.md")]

#[cfg(all(feature = "wasm-api", target_arch = "wasm32", target_os = "unknown"))]
mod wasm;

pub use deluac_core::{
  self as core, func, listing, Chunk, Constant, Function, Layout, LuaVersion, Prototype,
};

#[cfg(feature = "decompiler")]
pub use deluac_decompiler::{
  self as decompiler, exports, inspection, reconstruct, render_source, source, OptimizationLevel,
};

#[cfg(feature = "decompiler")]
pub use source::{render_source_with_options, GenerateOptions, Header, HeaderError, SourceOptions};

#[cfg(feature = "vm")]
pub use deluac_vm as vm;

/// Decode a binary chunk and return Lua source without a verification header.
///
/// Uses the default string encoding and round-trip optimization. No Lua code
/// runs. For a decoded [Chunk], use [render_source] to write directly to a
/// buffer or [source::render_source_with_encoding] to select the encodings.
#[cfg(feature = "decompiler")]
pub fn decompile(bytes: &[u8]) -> decompiler::Result<Vec<u8>> {
  decompile_with_options(bytes, &SourceOptions::default())
}

/// Decode and decompile bytecode with explicit formatting and encoding settings.
#[cfg(feature = "decompiler")]
pub fn decompile_with_options(
  bytes: &[u8],
  options: &SourceOptions,
) -> decompiler::Result<Vec<u8>> {
  decompile_with_header(bytes, options, &Header::default())
}

/// Use a previously parsed API header when choosing readable names.
#[cfg(feature = "decompiler")]
pub fn decompile_with_header(
  bytes: &[u8],
  options: &SourceOptions,
  header: &Header,
) -> decompiler::Result<Vec<u8>> {
  let chunk = Chunk::decode(bytes)?;
  let mut output = Vec::new();
  source::render_prototype_with_header(&chunk, 0, &mut output, options, header)?;
  Ok(output)
}
