#![cfg(feature = "lua51")]

use anyhow::Result;
use deluac_core::{Chunk, Layout, LuaVersion};
use deluac_vm::{adapt_bytecode, load, load_bytecode, Compiler, Lua};

#[test]
fn source_and_foreign_bytecode_load_without_running() -> Result<()> {
  let lua = Lua::new();
  let text = load(&lua, "sample", b"\xef\xbb\xbfloaded = true; return 17")?;
  let chunk = Chunk::decode(&text.dump(false))?;
  let foreign = Layout {
    little_endian: !chunk.layout.little_endian,
    int: 2,
    size_t: 4,
    ..chunk.layout
  };
  let bytes = chunk.encode(foreign)?;
  assert_eq!(Layout::parse(&bytes)?, foreign);
  let adapted = Chunk::decode(&adapt_bytecode(&lua, &bytes)?)?;
  assert_eq!(adapted.layout, chunk.layout);
  assert!(adapted.matches_after_resolving_references(&chunk));
  let binary = load_bytecode(&lua, "binary", &bytes)?;
  let detected = load(&lua, "auto", &bytes)?;
  assert!(lua.globals().get::<_, Option<bool>>("loaded")?.is_none());
  for function in [text, binary, detected] {
    assert_eq!(function.call::<_, i64>(())?, 17);
  }
  assert!(lua.globals().get::<_, bool>("loaded")?);
  Ok(())
}

#[test]
fn compiler_only_accepts_source_and_loader_checks_the_dialect() -> Result<()> {
  let compiler = Compiler::default();
  let chunk = compiler.compile(b"error('never run')", "sample")?;
  assert_eq!(chunk.version(), LuaVersion::Lua51);
  assert_eq!(chunk.main.source, b"sample\0");
  assert_eq!(chunk.main.lines.len(), chunk.main.code.len());
  let mut bytes = chunk.encode(chunk.layout)?;
  assert!(compiler.compile(&bytes, "binary").is_err());
  bytes[4] = LuaVersion::Lua54 as u8;
  let lua = Lua::new();
  assert!(load(&lua, "wrong", &bytes).is_err());
  assert!(load_bytecode(&lua, "text", b"return 1").is_err());
  assert!(load(&lua, "bad", b"\x1bLua").is_err());
  Ok(())
}
