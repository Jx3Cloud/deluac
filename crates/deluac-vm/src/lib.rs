#![cfg(feature = "lua51")]
#![doc = include_str!("../README.md")]

use anyhow::{Context, Result};
use deluac_core::{Chunk, Layout, LuaVersion, LUA};
pub use mlua;
pub use mlua::Lua;
use mlua::{ChunkMode, Function};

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
    Chunk::decode(&bytes).context("decode recompiled chunk")
  }
}

fn vm_layout(lua: &Lua) -> Result<Layout> {
  if let Some(layout) = lua.app_data_ref::<Layout>() {
    return Ok(*layout);
  }
  let layout = Layout::parse(&lua.load("return").into_function()?.dump(false))?;
  lua.set_app_data(layout);
  Ok(layout)
}

/// Convert a Lua 5.1 chunk to the byte order and scalar widths of this VM.
pub fn adapt_bytecode(lua: &Lua, bytes: &[u8]) -> Result<Vec<u8>> {
  anyhow::ensure!(
    LuaVersion::detect(bytes)? == LuaVersion::Lua51,
    "the bundled VM requires Lua 5.1 bytecode"
  );
  Chunk::decode(bytes)?.encode(vm_layout(lua)?)
}

/// Adapt and load trusted bytecode without executing it.
pub fn load_bytecode<'a>(lua: &'a Lua, name: &str, bytes: &[u8]) -> Result<Function<'a>> {
  Ok(
    lua
      .load(adapt_bytecode(lua, bytes)?)
      .set_name(format!("@{name}"))
      .set_mode(ChunkMode::Binary)
      .into_function()?,
  )
}

/// Load trusted bytecode or Lua source, accepting an optional UTF-8 BOM in text.
pub fn load<'a>(lua: &'a Lua, name: &str, bytes: &[u8]) -> Result<Function<'a>> {
  if bytes.starts_with(LUA) {
    load_bytecode(lua, name, bytes)
  } else {
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    Ok(
      lua
        .load(text)
        .set_name(format!("@{name}"))
        .set_mode(ChunkMode::Text)
        .into_function()?,
    )
  }
}
