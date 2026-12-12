//! Load Lua chunks into the bundled VM using its own serialized layout.

use crate::func::{Chunk, Layout, LUA};
use anyhow::Result;
use mlua::{ChunkMode, Function, Lua};

fn vm_layout(lua: &Lua) -> Result<Layout> {
  if let Some(layout) = lua.app_data_ref::<Layout>() {
    return Ok(*layout);
  }
  let layout = Layout::parse(&lua.load("return").into_function()?.dump(false))?;
  lua.set_app_data(layout);
  Ok(layout)
}

pub fn adapt_bytecode(lua: &Lua, bytes: &[u8]) -> Result<Vec<u8>> {
  let chunk = Chunk::decode(bytes)?;
  anyhow::ensure!(
    chunk.version() == crate::func::LuaVersion::Lua51,
    "the bundled VM requires Lua 5.1 bytecode"
  );
  chunk.encode(vm_layout(lua)?)
}

pub fn load_bytecode<'a>(lua: &'a Lua, name: &str, bytes: &[u8]) -> Result<Function<'a>> {
  Ok(
    lua
      .load(bytes)
      .set_name(format!("@{name}"))
      .set_mode(ChunkMode::Binary)
      .into_function()?,
  )
}

pub fn load<'a>(lua: &'a Lua, name: &str, bytes: &[u8]) -> Result<Function<'a>> {
  if bytes.starts_with(LUA) {
    load_bytecode(lua, name, &adapt_bytecode(lua, bytes)?)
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
