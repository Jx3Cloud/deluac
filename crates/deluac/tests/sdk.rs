use deluac::{core, Chunk, LuaVersion};

#[test]
fn detection_is_independent_of_the_selected_dialects() -> core::Result<()> {
  for (version, selected) in [
    (LuaVersion::Lua51, cfg!(feature = "lua51")),
    (LuaVersion::Lua52, cfg!(feature = "lua52")),
    (LuaVersion::Lua53, cfg!(feature = "lua53")),
    (LuaVersion::Lua54, cfg!(feature = "lua54")),
    (LuaVersion::Lua55, cfg!(feature = "lua55")),
  ] {
    let header = [0x1b, b'L', b'u', b'a', version as u8, 0];
    assert_eq!(LuaVersion::detect(&header)?, version);
    // Other workspace members can enable extra dialects in the libraries.
    if selected {
      assert!(version.is_enabled());
      #[cfg(feature = "decompiler")]
      assert!(deluac::decompiler::supports(version));
    }
  }
  Ok(())
}

#[test]
fn sdk_and_library_paths_share_the_same_types_and_errors() {
  let decode: fn(&[u8]) -> core::Result<deluac::func::Chunk> = Chunk::decode;
  assert!(matches!(
    decode(b"text"),
    Err(core::Error::MissingSignature)
  ));
  #[cfg(feature = "decompiler")]
  assert!(matches!(
    deluac::decompile(b"text"),
    Err(deluac::decompiler::Error::Bytecode(
      core::Error::MissingSignature
    ))
  ));
}

#[cfg(feature = "vm")]
#[test]
fn prepared_bytecode_works_across_the_sdk() -> Result<(), Box<dyn std::error::Error>> {
  use deluac::vm::{load_bytecode, prepare, Lua};

  let lua = Lua::new();
  let bytes = prepare(&lua, "example", b"return 6 * 7")?;
  let chunk: deluac_core::Chunk = Chunk::decode(&bytes)?;
  assert_eq!(chunk.version(), LuaVersion::Lua51);
  assert_eq!(chunk.encode(chunk.layout)?, bytes);
  let mut listing = Vec::new();
  deluac::listing::listing(&chunk, None, &mut listing)?;
  assert!(String::from_utf8(listing)?.contains("RETURN"));
  let function = load_bytecode(&lua, "cached", &bytes)?;
  assert_eq!(function.call::<_, i64>(())?, 42);

  #[cfg(feature = "decompiler")]
  {
    let mut rendered = Vec::new();
    deluac::source::render_source(&chunk, &mut rendered, deluac::OptimizationLevel::Roundtrip)?;
    let recovered = deluac::decompile(&bytes)?;
    assert_eq!(recovered, rendered);
    let compiled = deluac::vm::Compiler::default().compile(&recovered, "recovered")?;
    assert!(chunk.matches_after_resolving_references(&compiled));
  }
  Ok(())
}
