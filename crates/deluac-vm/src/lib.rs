#![cfg(feature = "lua51")]
#![doc = include_str!("../README.md")]

use deluac_core::{Chunk, Layout, LuaVersion, LUA};
pub use mlua;
pub use mlua::Lua;
use mlua::{ChunkMode, Function};
use std::borrow::Cow;
use std::sync::OnceLock;

/// The result of preparing, compiling or loading Lua code.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors from the bundled Lua VM and its bytecode adapter.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
  #[error("the bundled VM requires Lua 5.1 bytecode")]
  UnsupportedVersion(LuaVersion),
  #[error(transparent)]
  Bytecode(#[from] deluac_core::Error),
  #[error("decode recompiled chunk")]
  RecompiledChunk(#[source] deluac_core::Error),
  #[error(transparent)]
  Lua(#[from] mlua::Error),
}

/// Label used in the source verification report.
pub const BUNDLED_COMPILER: &str = "Lua 5.1.5 (bundled)";

/// A reusable compiler for round-trip verification. Compiling never executes the source.
#[derive(Default)]
pub struct Compiler {
  lua: Lua,
}

impl Compiler {
  /// Compile Lua source and retain the name and line information from Lua 5.1.
  pub fn compile(&self, source: &[u8], name: &str) -> Result<Chunk> {
    let bytes = self
      .lua
      .load(source)
      .set_name(name)
      .set_mode(ChunkMode::Text)
      .into_function()?
      .dump(false);
    Chunk::decode(&bytes).map_err(Error::RecompiledChunk)
  }
}

/// Controls how [prepare_with_options] handles Lua 5.1 bytecode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrepareOptions {
  /// Expose unnamed upvalues to Lua 5.1's debug API, including those in
  /// nested functions. Existing names are preserved. Off by default.
  pub repair_upvalue_names: bool,
}

fn vm_layout(lua: &Lua) -> Result<Layout> {
  // All states use the same vendored Lua build. Probe its actual bytecode
  // header once, without reserving the caller's mlua application data.
  static NATIVE: OnceLock<Layout> = OnceLock::new();
  if let Some(layout) = NATIVE.get() {
    return Ok(*layout);
  }
  let layout = Layout::parse(&lua.load("return").into_function()?.dump(false))?;
  Ok(*NATIVE.get_or_init(|| layout))
}

fn native_bytecode<'a>(
  lua: &Lua,
  bytes: &'a [u8],
  options: PrepareOptions,
) -> Result<Cow<'a, [u8]>> {
  let version = LuaVersion::detect(bytes)?;
  if version != LuaVersion::Lua51 {
    return Err(Error::UnsupportedVersion(version));
  }
  let target = vm_layout(lua)?;
  if !options.repair_upvalue_names {
    return Ok(Chunk::convert_layout(bytes, target)?);
  }
  let mut chunk = Chunk::decode(bytes)?;
  if chunk.repair_lua51_upvalue_names() == 0 && chunk.layout == target {
    return Ok(Cow::Borrowed(bytes));
  }
  Ok(Cow::Owned(chunk.encode(target)?))
}

/// Convert trusted Lua 5.1 bytecode to this VM's layout, preserving debug data.
pub fn adapt_bytecode(lua: &Lua, bytes: &[u8]) -> Result<Vec<u8>> {
  Ok(native_bytecode(lua, bytes, PrepareOptions::default())?.into_owned())
}

/// Compile source or adapt trusted bytecode for repeated loading with [load_bytecode].
/// The owned bytes outlive this Lua state. No Lua code is executed.
pub fn prepare(lua: &Lua, name: &str, bytes: &[u8]) -> Result<Vec<u8>> {
  prepare_with_options(lua, name, bytes, PrepareOptions::default())
}

/// Like [prepare], with optional repair of stripped upvalue names.
/// A compatible layout with repair disabled requires only a header check.
pub fn prepare_with_options(
  lua: &Lua,
  name: &str,
  bytes: &[u8],
  options: PrepareOptions,
) -> Result<Vec<u8>> {
  if bytes.starts_with(LUA) {
    Ok(native_bytecode(lua, bytes, options)?.into_owned())
  } else {
    Ok(load_source(lua, name, bytes)?.dump(false))
  }
}

/// Adapt and load trusted bytecode without executing it.
pub fn load_bytecode<'a>(lua: &'a Lua, name: &str, bytes: &[u8]) -> Result<Function<'a>> {
  let native = native_bytecode(lua, bytes, PrepareOptions::default())?;
  Ok(
    lua
      .load(native.as_ref())
      .set_name(format!("@{name}"))
      .set_mode(ChunkMode::Binary)
      .into_function()?,
  )
}

fn load_source<'a>(lua: &'a Lua, name: &str, bytes: &[u8]) -> Result<Function<'a>> {
  let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
  Ok(
    lua
      .load(text)
      .set_name(format!("@{name}"))
      .set_mode(ChunkMode::Text)
      .into_function()?,
  )
}

/// Load trusted bytecode or Lua source, accepting an optional UTF-8 BOM in text.
pub fn load<'a>(lua: &'a Lua, name: &str, bytes: &[u8]) -> Result<Function<'a>> {
  if bytes.starts_with(LUA) {
    load_bytecode(lua, name, bytes)
  } else {
    load_source(lua, name, bytes)
  }
}
