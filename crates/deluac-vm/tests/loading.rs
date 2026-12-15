#![cfg(feature = "lua51")]

use deluac_core::{Chunk, Layout, LuaVersion};
use deluac_vm::{
  adapt_bytecode, load, load_bytecode, mlua, prepare, prepare_with_options, Compiler, Error, Lua,
  PrepareOptions, Result,
};

const REPAIR: PrepareOptions = PrepareOptions {
  repair_upvalue_names: true,
};

#[test]
fn prepared_source_can_be_cached_across_states_without_executing_it() -> Result<()> {
  let cached = {
    let lua = Lua::new();
    let text = b"\xef\xbb\xbfcalls = (calls or 0) + 1\nreturn calls";
    let bytes = prepare(&lua, "cached.lua", text)?;
    assert_eq!(
      prepare_with_options(&lua, "cached.lua", text, REPAIR)?,
      bytes
    );
    assert!(lua.globals().get::<_, Option<i64>>("calls")?.is_none());
    let chunk = Chunk::decode(&bytes)?;
    assert_eq!(chunk.main.source, b"@cached.lua\0");
    assert!(!chunk.main.lines.is_empty());
    assert_eq!(prepare(&lua, "different-name", &bytes)?, bytes);
    assert!(matches!(
      prepare(&lua, "invalid", b"return ("),
      Err(Error::Lua(mlua::Error::SyntaxError { .. }))
    ));
    bytes
  };
  for _ in 0..2 {
    let lua = Lua::new();
    for expected in 1..=2 {
      let function = load_bytecode(&lua, "from-cache", &cached)?;
      assert_eq!(function.call::<_, i64>(())?, expected);
    }
  }
  Ok(())
}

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
  // Application data belongs to the caller, even when keyed by Layout.
  lua.set_app_data(foreign);
  let cached = prepare(&lua, "foreign", &bytes)?;
  assert_eq!(*lua.app_data_ref::<Layout>().unwrap(), foreign);
  assert_eq!(cached, text.dump(false));
  assert_eq!(adapt_bytecode(&lua, &cached)?, cached);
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
fn optional_repair_exposes_nested_slots_without_replacing_names() -> Result<()> {
  // SAFETY: Only the trusted test program below runs with the debug library.
  let lua = unsafe { Lua::unsafe_new_with(mlua::StdLib::DEBUG, mlua::LuaOptions::default()) };
  let source = b"local a, b = 10, 20
    return function(c)
      return function() return a + b + c end
    end";
  let original = prepare(&lua, "captures", source)?;
  assert_eq!(
    prepare_with_options(&lua, "named", &original, REPAIR)?,
    original
  );
  let mut chunk = Chunk::decode(&original)?;
  let parent = &mut chunk.main.children[0];
  assert_eq!(parent.signature[0], 2);
  parent.upvalues.truncate(1);
  let kept = parent.upvalues[0].clone();
  let nested = &mut parent.children[0];
  assert_eq!(nested.signature[0], 3);
  nested.upvalues.clear();

  let stripped = chunk.encode(chunk.layout)?;
  let foreign = Layout {
    little_endian: !chunk.layout.little_endian,
    ..chunk.layout
  };
  let foreign_bytes = chunk.encode(foreign)?;
  assert_eq!(prepare(&lua, "stripped", &stripped)?, stripped);
  assert_eq!(prepare(&lua, "foreign", &foreign_bytes)?, stripped);
  let repaired = prepare_with_options(&lua, "stripped", &stripped, REPAIR)?;
  assert_eq!(
    prepare_with_options(&lua, "foreign", &foreign_bytes, REPAIR)?,
    repaired
  );
  assert_eq!(
    prepare_with_options(&lua, "again", &repaired, REPAIR)?,
    repaired
  );
  let decoded = Chunk::decode(&repaired)?;
  let parent = &decoded.main.children[0];
  assert_eq!(parent.upvalues, [kept, vec![0]]);
  assert_eq!(parent.children[0].upvalues, [vec![0], vec![0], vec![0]]);
  assert!(decoded.matches_after_resolving_references(&chunk));

  let make: mlua::Function = load_bytecode(&lua, "repaired", &repaired)?.call(())?;
  let closure: mlua::Function = make.call(12)?;
  assert_eq!(closure.call::<_, i64>(())?, 42);
  let debug: mlua::Table = lua.globals().get("debug")?;
  let get: mlua::Function = debug.get("getupvalue")?;
  let set: mlua::Function = debug.get("setupvalue")?;
  for index in 1..=3 {
    let (name, value): (String, i64) = get.call((closure.clone(), index))?;
    assert_eq!(name, "");
    assert_eq!(
      set.call::<_, String>((closure.clone(), index, value + 1))?,
      ""
    );
  }
  assert_eq!(closure.call::<_, i64>(())?, 45);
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
  for options in [PrepareOptions::default(), REPAIR] {
    assert!(matches!(
      prepare_with_options(&lua, "wrong", &bytes, options),
      Err(Error::UnsupportedVersion(LuaVersion::Lua54))
    ));
  }
  assert!(matches!(
    prepare(&lua, "truncated", b"\x1bLua\x51\0"),
    Err(Error::Bytecode(deluac_core::Error::TruncatedHeader))
  ));
  assert!(load(&lua, "wrong", &bytes).is_err());
  assert!(load_bytecode(&lua, "text", b"return 1").is_err());
  assert!(load(&lua, "bad", b"\x1bLua").is_err());
  Ok(())
}
