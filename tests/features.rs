use anyhow::Result;
use deluac_core::listing::listing;
use deluac_core::{Chunk, Function, Layout, LuaVersion, LUA};
use deluac_decompiler::source::{reconstruct, render_source, OptimizationLevel};
use std::process::Command;

const VERSIONS: &[(LuaVersion, bool, &[&str])] = &[
  (
    LuaVersion::Lua51,
    cfg!(feature = "lua51"),
    &["5.1.2", "5.1.5"],
  ),
  (LuaVersion::Lua52, cfg!(feature = "lua52"), &["5.2.4"]),
  (LuaVersion::Lua53, cfg!(feature = "lua53"), &["5.3.6"]),
  (LuaVersion::Lua54, cfg!(feature = "lua54"), &["5.4.9"]),
  (LuaVersion::Lua55, cfg!(feature = "lua55"), &["5.5.1"]),
];

#[test]
fn cli_advertises_only_its_own_versions() -> Result<()> {
  let binary = env!("CARGO_BIN_EXE_deluac");
  let output = Command::new(binary).arg("--help").output()?;
  assert!(output.status.success());
  let help = String::from_utf8(output.stdout)?;
  let mut expected = Vec::new();
  for &(version, enabled, releases) in VERSIONS {
    if enabled {
      assert!(version.is_enabled());
      assert!(deluac_decompiler::supports(version));
      expected.push(version.to_string());
    }
    for &release in releases {
      assert_eq!(help.contains(release), enabled, "{help}");
      if !enabled {
        let rejected = Command::new(binary)
          .args(["--source", "--lua-version", release, "input.luac"])
          .output()?;
        assert_eq!(rejected.status.code(), Some(2));
        assert!(String::from_utf8(rejected.stderr)?.contains(release));
      }
    }
  }
  if expected.is_empty() {
    assert!(help.contains("No Lua versions enabled."));
  } else {
    assert!(help
      .trim_end()
      .ends_with(&format!("Enabled Lua versions: {}", expected.join(", "))));
  }
  Ok(())
}

#[cfg(feature = "lua51")]
#[test]
fn source_verification_uses_the_callers_compiler() -> Result<()> {
  use deluac_decompiler::source::reconstruct_with_compiler;
  use deluac_vm::{Compiler, BUNDLED_COMPILER};

  let compiler = Compiler::default();
  let original = compiler.compile(b"return 42", "input")?;
  let mut source = Vec::new();
  reconstruct(&original, &mut source)?;
  assert!(std::str::from_utf8(&source)?.contains("Verification skipped"));

  source.clear();
  reconstruct_with_compiler(
    &original,
    &mut source,
    OptimizationLevel::Roundtrip,
    BUNDLED_COMPILER,
    |bytes| compiler.compile(bytes, "input"),
  )?;
  let text = std::str::from_utf8(&source)?;
  assert!(text.contains(BUNDLED_COMPILER));
  assert!(text.contains("Executable bytecode: identical"));
  Ok(())
}

// Build a single return independently of the reader or any installed Lua VM.
fn empty_function(version: LuaVersion) -> Chunk {
  use LuaVersion::*;
  let ret = match version {
    Lua51 => 30 | (1 << 23),
    Lua52 => 31 | (1 << 23),
    Lua53 => 38 | (1 << 23),
    Lua54 | Lua55 => 71,
  };
  Chunk {
    layout: Layout {
      little_endian: true,
      int: 4,
      size_t: 8,
      instruction: 4,
      number: 8,
      integral: false,
      integer: matches!(version, Lua53 | Lua54 | Lua55).then_some(8),
    },
    main: Function {
      version,
      source: vec![],
      first_line: 0,
      last_line: 0,
      signature: [0, 0, 0, 2],
      code: vec![ret],
      constants: vec![],
      children: vec![],
      lines: vec![],
      line_anchors: vec![],
      locals: vec![],
      upvalues: vec![],
      bindings: (version != Lua51).then(Vec::new),
      upvalue_kinds: vec![],
    },
  }
}

#[test]
fn invalid_register_ranges_keep_the_input_instruction_offset() {
  use LuaVersion::*;
  for &version in LuaVersion::ENABLED {
    if !deluac_decompiler::supports(version) {
      continue;
    }
    // LOADNIL R255 through R256 is impossible in either instruction format.
    let load_nil = match version {
      Lua51 => continue,
      Lua52 | Lua53 => 4 | (255 << 6) | (1 << 23),
      Lua54 | Lua55 => 8 | (255 << 7) | (1 << 16),
    };
    let mut chunk = empty_function(version);
    chunk.main.code = vec![0, load_nil];
    assert!(matches!(
      render_source(&chunk, &mut Vec::new(), OptimizationLevel::Roundtrip),
      Err(deluac_decompiler::Error::InvalidLoadNilRange { pc: 1 })
    ));
  }
}

#[test]
fn invalid_table_sizes_point_to_the_instruction_before_its_payload() {
  for (version, extra_arg) in [(LuaVersion::Lua54, 82), (LuaVersion::Lua55, 84)] {
    if !deluac_decompiler::supports(version) {
      continue;
    }
    let mut chunk = empty_function(version);
    // NEWTABLE's B operand is in the first word, even with an EXTRAARG.
    chunk.main.code = vec![0, 19 | (33 << 16), extra_arg];
    assert!(matches!(
      render_source(&chunk, &mut Vec::new(), OptimizationLevel::Roundtrip),
      Err(deluac_decompiler::Error::InvalidHashSize { pc: 1 })
    ));
  }
}

#[test]
fn feature_selection_applies_to_headers_and_constructed_chunks() -> Result<()> {
  let mut header = [0; 12];
  header[..4].copy_from_slice(LUA);
  for &(version, enabled, _) in VERSIONS {
    let chunk = empty_function(version);
    let mut output = Vec::new();
    header[4] = version as u8;
    let message = format!("--features lua{:x}", version as u8);
    if version.is_enabled() {
      let bytes = chunk.encode(chunk.layout)?;
      assert_eq!(Layout::parse(&bytes)?, chunk.layout);
      let decoded = Chunk::decode(&bytes)?;
      assert_eq!(decoded.version(), version);
      listing(&decoded, None, &mut output)?;
      assert!(std::str::from_utf8(&output)?.contains("RETURN"));
      output.clear();
      // Cargo can enable additional library features through other members.
      if !enabled {
        let input = tempfile::NamedTempFile::new()?;
        std::fs::write(input.path(), bytes)?;
        let rejected = Command::new(env!("CARGO_BIN_EXE_deluac"))
          .arg(input.path())
          .output()?;
        assert!(!rejected.status.success());
        assert!(String::from_utf8(rejected.stderr)?.contains(&message));
      }
    } else {
      for error in [
        Layout::parse(&header).unwrap_err(),
        Chunk::decode(&header).err().unwrap(),
        chunk.encode(chunk.layout).unwrap_err(),
        listing(&chunk, None, &mut output).unwrap_err(),
      ] {
        assert!(matches!(error, deluac_core::Error::VersionDisabled(v) if v == version));
        assert!(error.to_string().contains(&message), "{error}");
      }
      assert!(output.is_empty());
    }
    if deluac_decompiler::supports(version) {
      assert!(version.is_enabled());
      render_source(&chunk, &mut output, OptimizationLevel::Roundtrip)?;
      continue;
    }
    for error in [
      render_source(&chunk, &mut output, OptimizationLevel::Roundtrip).unwrap_err(),
      reconstruct(&chunk, &mut output).unwrap_err(),
    ] {
      assert!(matches!(error, deluac_decompiler::Error::VersionDisabled(v) if v == version));
      assert!(error.to_string().contains(&message), "{error}");
    }
    assert!(output.is_empty());
  }
  header[4] = 0x56;
  assert!(Layout::parse(&header)
    .unwrap_err()
    .to_string()
    .contains("unsupported Lua version/format"));
  Ok(())
}
