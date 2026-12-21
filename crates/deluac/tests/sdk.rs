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

#[cfg(all(feature = "vm", feature = "decompiler"))]
#[test]
fn declarations_can_be_reused_across_chunks() -> Result<(), Box<dyn std::error::Error>> {
  use deluac::{
    decompile_with_header, decompile_with_options, Header, OptimizationLevel, SourceOptions,
  };

  let header: Header = "function publish(message) end".parse()?;
  let readable = SourceOptions {
    optimization: OptimizationLevel::Readable,
    ..Default::default()
  };
  let lua = deluac::vm::Lua::new();
  for program in [
    "return function(x) publish(x) end",
    "function run(x) publish(x) end",
  ] {
    let mut chunk = Chunk::decode(&lua.load(program).into_function()?.dump(false))?;
    chunk.strip_debug();
    let bytes = chunk.encode(chunk.layout)?;
    let text = String::from_utf8(decompile_with_header(&bytes, &readable, &header)?)?;
    assert!(text.contains("publish(message)"), "{text}");
    assert!(!String::from_utf8(decompile_with_options(&bytes, &readable)?)?.contains("message"));
  }
  Ok(())
}

#[cfg(all(feature = "vm", feature = "decompiler"))]
#[test]
fn inspection_and_options_share_the_source_pipeline() -> Result<(), Box<dyn std::error::Error>> {
  use deluac::decompiler::inspection::Normalized;
  use deluac::source::{self, GenerateOptions, NumberFormat, QuoteStyle, SourceOptions};
  use deluac::vm::{prepare, Compiler, Lua};

  let lua = Lua::new();
  let bytes = prepare(
    &lua,
    "sample.lua",
    b"local k = 40\nreturn function(y) return k+y,'ok' end",
  )?;
  let combined = [bytes.as_slice(), b"suffix"].concat();
  assert!(matches!(
    Chunk::decode(&combined),
    Err(core::Error::TrailingBytes(6))
  ));
  let (mut chunk, rest) = Chunk::decode_prefix(&combined)?;
  assert_eq!(rest, b"suffix");
  assert_eq!(chunk.encode(chunk.layout)?, bytes);
  assert_eq!(
    chunk
      .prototypes()
      .map(|p| (p.id, p.parent, p.depth))
      .collect::<Vec<_>>(),
    [(0, None, 0), (1, Some(0), 1)]
  );

  let mut options = SourceOptions {
    generate: GenerateOptions {
      number_format: NumberFormat::Hex,
      quote_style: QuoteStyle::PreferSingle,
      ..Default::default()
    },
    ..Default::default()
  };
  let via_sdk = deluac::decompile_with_options(&bytes, &options)?;
  let text = std::str::from_utf8(&via_sdk)?;
  assert!(text.contains("0x28") && text.contains("'ok'"));
  let program = Normalized::new(&chunk, 0, &options)?;
  assert_eq!(
    program.codes().map(|(id, _)| id).collect::<Vec<_>>(),
    [0, 1]
  );
  let analysis = program.analyze();
  assert!(analysis.graphs().all(|(_, graph)| graph.iter().count() > 0));
  let mut events = Vec::new();
  let lifted = analysis.lift(|s| events.push((s.id, s.pass, s.before)));
  assert!(events.contains(&(1, "simplify", true)) && events.contains(&(1, "simplify", false)));
  let mut names = Vec::new();
  lifted.visit(|id, body| names.push((id, body.is_some())));
  assert_eq!(names, [(0, true), (1, true)]);
  let mut via_inspection = Vec::new();
  lifted.render(&mut via_inspection)?;
  assert_eq!(via_inspection, via_sdk);
  let compiler = Compiler::default();
  let solved =
    source::solve_roundtrip_with_options(&chunk, options.encoding, &options.generate, |body| {
      compiler.compile(body, "recovered")
    })?;
  assert_eq!(via_sdk, solved.source);
  assert!(chunk.matches_after_resolving_references(&solved.compiled));
  assert!(matches!(
    source::render_prototype(&chunk, 2, &mut Vec::new(), &options),
    Err(deluac::decompiler::Error::MissingPrototype(2))
  ));
  options.generate.indent_width = 65;
  assert!(matches!(
    deluac::decompile_with_options(&bytes, &options),
    Err(deluac::decompiler::Error::InvalidIndentWidth)
  ));

  chunk.strip_debug();
  assert!(chunk.prototypes().all(|p| p.function.source.is_empty()
    && p.function.locals.is_empty()
    && p.function.upvalues.is_empty()
    && p.function.lines.is_empty()));
  let stripped = chunk.encode(chunk.layout)?;
  assert_eq!(Chunk::decode(&stripped)?.encode(chunk.layout)?, stripped);
  let captured: deluac::vm::mlua::Function = lua.load(&stripped).eval()?;
  assert_eq!(captured.call::<_, (i64, String)>(2)?, (42, "ok".into()));
  assert!(Chunk::decode(&bytes)?.matches_after_resolving_references(&chunk));
  Ok(())
}
