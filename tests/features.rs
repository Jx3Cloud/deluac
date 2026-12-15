use anyhow::Result;
use deluac::func::{Chunk, Function, Layout, LuaVersion, LUA};
use deluac::listing::listing;
use deluac::source::{reconstruct, render_source, OptimizationLevel};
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
fn library_and_cli_agree_on_enabled_versions() -> Result<()> {
  let binary = env!("CARGO_BIN_EXE_deluac");
  let output = Command::new(binary).arg("--help").output()?;
  assert!(output.status.success());
  let help = String::from_utf8(output.stdout)?;
  let mut expected = Vec::new();
  for &(version, enabled, releases) in VERSIONS {
    assert_eq!(version.is_enabled(), enabled);
    if enabled {
      expected.push(version);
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
  assert_eq!(LuaVersion::ENABLED, expected);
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
fn feature_selection_applies_to_headers_and_constructed_chunks() -> Result<()> {
  let mut header = [0; 12];
  header[..4].copy_from_slice(LUA);
  for &(version, enabled, _) in VERSIONS {
    let chunk = empty_function(version);
    let mut output = Vec::new();
    if enabled {
      let bytes = chunk.encode(chunk.layout)?;
      assert_eq!(Layout::parse(&bytes)?, chunk.layout);
      let decoded = Chunk::decode(&bytes)?;
      assert_eq!(decoded.version(), version);
      listing(&decoded, None, &mut output)?;
      assert!(String::from_utf8(output)?.contains("RETURN"));
      render_source(&decoded, &mut Vec::new(), OptimizationLevel::Roundtrip)?;
      continue;
    }
    header[4] = version as u8;
    let message = format!("--features lua{:x}", version as u8);
    for error in [
      Layout::parse(&header).unwrap_err(),
      Chunk::decode(&header).err().unwrap(),
      chunk.encode(chunk.layout).unwrap_err(),
      listing(&chunk, None, &mut output).unwrap_err(),
      render_source(&chunk, &mut output, OptimizationLevel::Roundtrip).unwrap_err(),
      reconstruct(&chunk, &mut output).unwrap_err(),
    ] {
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
