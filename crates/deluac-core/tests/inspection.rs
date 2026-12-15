use deluac_core::{
  Argument, Chunk, Constant, Error, Function, GlobalAccessKind, Layout, LuaVersion, Result,
  UpvalueBinding, LUA,
};
use std::borrow::Cow;
use LuaVersion::*;

fn chunk(version: LuaVersion, code: Vec<u32>) -> Chunk {
  let bindings = version
    .has_bindings()
    .then(|| vec![UpvalueBinding::Stack(0)]);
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
      code,
      bindings,
      signature: [u8::from(version.has_bindings()), 0, 0, 4],
      constants: vec![
        Constant::String(b"input\0".to_vec()),
        Constant::String(b"\xff\0out\0".to_vec()),
      ],
      upvalue_kinds: if matches!(version, Lua54 | Lua55) {
        vec![0]
      } else {
        vec![]
      },
      first_line: 0,
      last_line: 0,
      source: vec![],
      children: vec![],
      lines: vec![],
      line_anchors: vec![],
      locals: vec![],
      upvalues: vec![],
    },
  }
}

#[test]
fn detection_is_independent_of_decoder_features() {
  for version in [Lua51, Lua52, Lua53, Lua54, Lua55] {
    let mut prefix = LUA.to_vec();
    prefix.push(version as u8);
    assert!(matches!(
      LuaVersion::detect(&prefix),
      Err(Error::TruncatedHeader)
    ));
    prefix.push(0);
    assert_eq!(LuaVersion::detect(&prefix).unwrap(), version);
    assert!(matches!(
      Layout::parse(&prefix),
      Err(Error::TruncatedHeader)
    ));
    prefix[5] = 1;
    assert!(matches!(
      LuaVersion::detect(&prefix),
      Err(Error::UnsupportedFormat { version: byte, format: 1 }) if byte == version as u8
    ));
    if !version.is_enabled() {
      let chunk = chunk(version, vec![]);
      assert!(matches!(chunk.main.instructions(), Err(Error::VersionDisabled(v)) if v == version));
      assert!(matches!(chunk.globals(), Err(Error::VersionDisabled(v)) if v == version));
    }
  }
  assert!(matches!(
    LuaVersion::detect(b"return 1"),
    Err(Error::MissingSignature)
  ));
  assert!(matches!(
    LuaVersion::detect(b"\x1bLua\x56\0"),
    Err(Error::UnsupportedFormat {
      version: 0x56,
      format: 0
    })
  ));
}

#[test]
fn decoding_and_listing_keep_the_failure_location_and_cause() -> Result<()> {
  use deluac_core::listing::listing;
  use std::error::Error as _;
  for &version in LuaVersion::ENABLED {
    let original = chunk(version, vec![u32::MAX]);
    let bytes = original.encode(original.layout)?;
    let error = Chunk::decode(&bytes[..bytes.len() - 1]).err().unwrap();
    let Error::Decode { offset, ref source } = error else {
      panic!("expected a decoding error, got {error:?}");
    };
    assert!(offset > 0 && offset < bytes.len());
    assert!(
      matches!(**source, Error::TruncatedChunk),
      "{version} {error:?}"
    );
    assert_eq!(error.source().unwrap().to_string(), "truncated chunk");

    let error = listing(&original, None, &mut Vec::new()).unwrap_err();
    let Error::Listing { prototype, source } = error else {
      panic!("expected a listing error, got {error:?}");
    };
    assert_eq!(prototype, "main");
    assert!(matches!(
      *source,
      Error::UnknownOpcode { version: v, pc: 0, .. } if v == version
    ));
    assert!(matches!(
      listing(&original, Some(42), &mut Vec::new()),
      Err(Error::MissingFunction { line: 42 })
    ));
  }
  Ok(())
}

#[test]
fn layout_conversion_borrows_native_bytes_and_round_trips_foreign_bytes() -> Result<()> {
  for &version in LuaVersion::ENABLED {
    let mut original = chunk(version, vec![0; 260]);
    original.main.lines = (1..=260).collect();
    original.main.source = b"@sample\0".to_vec();
    original
      .main
      .constants
      .push(Constant::Number(0x7ff8_0000_0000_1234));
    let layout = original.layout;
    let bytes = original.encode(layout)?;
    let same = Chunk::convert_layout(&bytes, layout)?;
    assert!(matches!(same, Cow::Borrowed(_)));
    assert_eq!(same.as_ptr(), bytes.as_ptr());
    let other = Layout {
      little_endian: !layout.little_endian,
      instruction: 8,
      ..layout
    };
    let converted = Chunk::convert_layout(&bytes, other)?;
    assert!(matches!(converted, Cow::Owned(_)));
    assert_eq!(Layout::parse(&converted)?, other);
    assert_eq!(Chunk::convert_layout(&converted, layout)?, bytes);
    let narrow = Layout {
      number: 4,
      ..layout
    };
    assert!(matches!(
      Chunk::convert_layout(&bytes, narrow),
      Err(Error::NumberModelMismatch { chunk, target }) if chunk == layout && target == narrow
    ));
    assert!(matches!(
      Chunk::convert_layout(&bytes[..6], layout),
      Err(Error::TruncatedHeader)
    ));
  }
  Ok(())
}

#[test]
fn upvalue_repair_is_explicit_recursive_and_specific_to_lua51() -> Result<()> {
  for &version in LuaVersion::ENABLED {
    let mut original = chunk(version, vec![0]);
    let mut child = chunk(version, vec![0]).main;
    if version == Lua51 {
      original.main.signature[0] = 3;
      original.main.upvalues = vec![b"\xffkept\0".to_vec(), vec![]];
      child.signature[0] = 2;
      child.upvalues = vec![vec![0]];
    }
    original.main.children.push(child);
    let bytes = original.encode(original.layout)?;
    let mut decoded = Chunk::decode(&bytes)?;
    assert_eq!(decoded.encode(decoded.layout)?, bytes);
    if version == Lua51 {
      assert_eq!(decoded.repair_lua51_upvalue_names(), 3);
      assert_eq!(
        decoded.main.upvalues,
        [b"\xffkept\0".to_vec(), vec![0], vec![0]]
      );
      assert_eq!(decoded.main.children[0].upvalues, [vec![0], vec![0]]);
      assert!(decoded.main.same_prototype_code(&original.main));
    } else {
      assert_eq!(decoded.repair_lua51_upvalue_names(), 0);
      assert_eq!(decoded.encode(decoded.layout)?, bytes);
    }
    assert_eq!(decoded.repair_lua51_upvalue_names(), 0);
  }
  Ok(())
}

#[test]
fn globals_keep_byte_names_and_separate_reads_from_writes() -> Result<()> {
  for &version in LuaVersion::ENABLED {
    let code = match version {
      Lua51 => vec![5, 7 | (1 << 14)], // GETGLOBAL, SETGLOBAL
      Lua52 | Lua53 => vec![6 | (256 << 14), 8 | (257 << 23)], // GETTABUP, SETTABUP
      Lua54 | Lua55 => vec![11, 15 | (1 << 16)],
    };
    let original = chunk(version, code);
    let decoded = Chunk::decode(&original.encode(original.layout)?)?;
    let names = decoded.globals()?;
    assert_eq!(names.reads, [b"input".as_slice()].into());
    assert_eq!(names.writes, [b"\xff\0out".as_slice()].into());
    assert_eq!(names.dynamic_reads + names.dynamic_writes, 0);
    let sites = decoded.global_accesses()?;
    assert_eq!(sites.len(), 2);
    assert_eq!((sites[0].pc, sites[0].kind), (0, GlobalAccessKind::Read));
    assert_eq!((sites[1].pc, sites[1].kind), (1, GlobalAccessKind::Write));
  }
  Ok(())
}

#[cfg(feature = "lua51")]
#[test]
fn lua51_inline_data_does_not_create_instructions_or_globals() -> Result<()> {
  // SETLIST's block number has the same low bits as GETGLOBAL.
  let mut root = chunk(Lua51, vec![34, 5, 36, 0, 7]);
  let mut child = chunk(Lua51, vec![5]).main;
  child.signature[0] = 1;
  root.main.children.push(child);
  let mut pcs = Vec::new();
  root.walk_instructions(|path, function, step| {
    assert_eq!(step.words[0], function.code[step.pc]);
    pcs.push((
      path.to_vec(),
      step.pc,
      step.opcode.mnemonic(),
      step.words.len(),
    ));
  })?;
  assert_eq!(
    pcs,
    [
      (vec![], 0, "SETLIST", 2),
      (vec![], 2, "CLOSURE", 2),
      (vec![], 4, "SETGLOBAL", 1),
      (vec![0], 0, "GETGLOBAL", 1),
    ]
  );
  let accesses = root.global_accesses()?;
  assert_eq!(accesses.len(), 2);
  assert_eq!(accesses[1].prototype, [0]);
  root.main.code[3] = 5;
  assert!(matches!(
    root.global_accesses(),
    Err(Error::InvalidClosureBinding { pc: 3 })
  ));
  root.main.code.truncate(3);
  assert!(matches!(
    root.main.instructions(),
    Err(Error::MissingClosureBinding)
  ));
  root.main.code = vec![5 | (10 << 14)];
  assert!(matches!(root.globals(), Err(Error::InvalidGlobalKey(10))));
  Ok(())
}

#[test]
fn closures_follow_the_environment_binding_even_when_stripped_or_shadowed() -> Result<()> {
  for &version in LuaVersion::ENABLED.iter().filter(|v| v.has_bindings()) {
    let mut root = chunk(version, vec![]);
    let read = |slot: u32| match version {
      Lua52 | Lua53 => 6 | (slot << 23) | (256 << 14),
      _ => 11 | (slot << 16),
    };
    let mut child = chunk(version, vec![read(0), read(1)]).main;
    child.signature[0] = 2;
    child.bindings = Some(vec![UpvalueBinding::Stack(0), UpvalueBinding::Outer(0)]);
    let mut grandchild = chunk(version, vec![read(0)]).main;
    grandchild.bindings = Some(vec![UpvalueBinding::Outer(1)]);
    child.children.push(grandchild);
    root.main.children.push(child);
    let sites = root.global_accesses()?;
    assert_eq!(sites.len(), 2);
    assert_eq!(sites[0].prototype, [0]);
    assert_eq!(sites[0].pc, 1);
    assert_eq!(sites[1].prototype, [0, 0]);
    root.main.children[0].bindings.as_mut().unwrap()[1] = UpvalueBinding::Stack(1);
    assert!(root.global_accesses()?.is_empty());
  }
  Ok(())
}

#[test]
fn extended_constants_keep_their_index_and_original_pc() -> Result<()> {
  for &version in LuaVersion::ENABLED.iter().filter(|v| v.has_bindings()) {
    let (load, extra) = match version {
      Lua52 => (2, 39 | (1 << 6)),
      Lua53 => (2, 46 | (1 << 6)),
      Lua54 => (4, 82 | (1 << 7)),
      Lua55 => (4, 84 | (1 << 7)),
      _ => unreachable!(),
    };
    let mut root = chunk(version, vec![load, extra, 0]);
    let instructions = root.main.instructions()?;
    assert_eq!(instructions.len(), 2);
    assert_eq!(instructions[0].extra, Some(Argument::Constant(1)));
    assert_eq!(instructions[1].pc, 2);
    root.main.code.remove(1);
    assert!(root.main.instructions().is_err());
  }
  Ok(())
}

#[test]
fn a_branch_can_bypass_the_register_that_provides_a_key() -> Result<()> {
  for &version in LuaVersion::ENABLED
    .iter()
    .filter(|v| matches!(v, Lua52 | Lua53))
  {
    let jump = if version == Lua52 { 23 } else { 30 };
    let mut root = chunk(version, vec![1, 6 | (1 << 6)]); // LOADK R0 K0 then GETTABUP R1 U0 R0
    assert_eq!(root.globals()?.reads.len(), 1);
    root.main.code.insert(0, jump | (131072 << 14));
    let names = root.globals()?;
    assert!(names.reads.is_empty());
    assert_eq!(names.dynamic_reads, 1);
  }
  Ok(())
}
