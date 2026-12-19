#![cfg(feature = "lua53")]

mod stock;

use anyhow::Result;
use deluac_core::listing::listing;
use deluac_core::{Chunk, Constant, Layout, LuaVersion, UpvalueBinding};
use deluac_decompiler::source::{compare_ir, reconstruct, render_source, OptimizationLevel};
use std::fs;
use std::process::Command;

// Stock Lua 5.3.6, stripped.
// local n = ...
// return function(x)
//   return print(x // 2, (x & n) | 8, ~x, x << 1 ~ n >> 2, x / 2.0, x % 3, x ^ -2)
// end
const EXAMPLE: &[u8] = b"\
\x1b\x4c\x75\x61\x53\x00\x19\x93\x0d\x0a\x1a\x0a\x04\x08\x04\x08\
\x08\x78\x56\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x28\x77\
\x40\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x02\x04\x00\
\x00\x00\x2d\x00\x00\x01\x6c\x00\x00\x00\x66\x00\x00\x01\x26\x00\
\x80\x00\x00\x00\x00\x00\x01\x00\x00\x00\x01\x00\x01\x00\x00\x00\
\x00\x02\x00\x00\x00\x04\x00\x00\x00\x01\x00\x09\x10\x00\x00\x00\
\x46\x00\x40\x00\x93\x40\x40\x00\xc5\x00\x80\x00\xd4\xc0\x00\x00\
\xd5\x80\xc0\x01\x1a\x01\x00\x00\x57\xc1\x40\x00\x85\x01\x80\x00\
\x98\x41\x40\x03\x56\x81\x81\x02\x92\x01\x41\x00\xd0\x41\x41\x00\
\x11\x82\x41\x00\x65\x00\x00\x04\x66\x00\x00\x00\x26\x00\x80\x00\
\x07\x00\x00\x00\x04\x06\x70\x72\x69\x6e\x74\x13\x02\x00\x00\x00\
\x00\x00\x00\x00\x13\x08\x00\x00\x00\x00\x00\x00\x00\x13\x01\x00\
\x00\x00\x00\x00\x00\x00\x03\x00\x00\x00\x00\x00\x00\x00\x40\x13\
\x03\x00\x00\x00\x00\x00\x00\x00\x13\xfe\xff\xff\xff\xff\xff\xff\
\xff\x02\x00\x00\x00\x00\x00\x01\x00\x00\x00\x00\x00\x00\x00\x00\
\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\
\x00\x00\x00\x00\x00";

fn render(chunk: &Chunk) -> Result<String> {
  let mut source = Vec::new();
  render_source(chunk, &mut source, OptimizationLevel::Roundtrip)?;
  Ok(String::from_utf8(source)?)
}

#[test]
fn stock_chunk_preserves_numeric_subtypes_opcodes_and_captures() -> Result<()> {
  let chunk = Chunk::decode(EXAMPLE)?;
  assert_eq!(Layout::parse(EXAMPLE)?, chunk.layout);
  assert_eq!(chunk.layout.integer, Some(8));
  assert_eq!(chunk.version(), LuaVersion::Lua53);
  assert_eq!(chunk.main.signature, [1, 0, 1, 2]);
  let child = &chunk.main.children[0];
  assert_eq!(child.version(), LuaVersion::Lua53);
  assert!(child.upvalues.is_empty());
  assert_eq!(
    child.bindings.as_deref(),
    Some([UpvalueBinding::Outer(0), UpvalueBinding::Stack(0)].as_slice())
  );
  assert!(matches!(child.constants[1], Constant::Integer(2)));
  assert!(matches!(child.constants[4], Constant::Number(n) if n == 2.0f64.to_bits()));
  assert!(matches!(child.constants[6], Constant::Integer(-2)));
  assert_eq!(chunk.encode(chunk.layout)?, EXAMPLE);
  let mut text = Vec::new();
  listing(&chunk, None, &mut text)?;
  let text = String::from_utf8(text)?;
  assert!(text.starts_with("Lua 5.3 "));
  for op in [
    "GETTABUP", "IDIV", "BAND", "BOR", "BNOT", "SHL", "SHR", "BXOR", "DIV", "MOD", "POW",
  ] {
    assert!(text.split_whitespace().any(|word| word == op), "{text}");
  }
  let mut source = Vec::new();
  reconstruct(&chunk, &mut source)?;
  let source = String::from_utf8(source)?;
  assert!(source.contains("Reconstructed Lua 5.3"));
  assert!(source.contains("return print("));
  for op in [
    " // 2", " & ", " | ", "~arg", " << ", " >> ", " ~ ", " / 2.0", " % 3", " ^ -2",
  ] {
    assert!(source.contains(op), "{source}");
  }
  #[cfg(feature = "lua51")]
  assert!(deluac_vm::adapt_bytecode(&deluac_vm::Lua::new(), EXAMPLE).is_err());
  Ok(())
}

#[test]
fn layout_transcoding_keeps_integer_and_float_widths_independent() -> Result<()> {
  let mut chunk = Chunk::decode(EXAMPLE)?;
  for integer in [4, 8] {
    for number in [4, 8] {
      let original = Layout {
        number,
        integer: Some(integer),
        ..chunk.layout
      };
      chunk.layout = original;
      let float = if number == 4 {
        u64::from(2.0f32.to_bits())
      } else {
        2.0f64.to_bits()
      };
      chunk.main.children[0].constants[4] = Constant::Number(float);
      let min = if integer == 4 {
        i64::from(i32::MIN)
      } else {
        i64::MIN
      };
      chunk.main.children[0].constants[6] = Constant::Integer(min);
      let bytes = chunk.encode(original)?;
      let alternate = Layout {
        little_endian: false,
        int: 2,
        instruction: 8,
        size_t: 4,
        ..original
      };
      let converted = Chunk::decode(&chunk.encode(alternate)?)?;
      assert_eq!(converted.layout, alternate);
      assert_eq!(converted.encode(original)?, bytes);
      assert!(chunk.matches_after_resolving_references(&converted));
      assert!(render(&converted)?.contains(if integer == 4 {
        "0x80000000)"
      } else {
        "0x8000000000000000)"
      }));
      let different = Layout {
        integer: Some(12 - integer),
        ..original
      };
      assert!(chunk.encode(different).is_err());
    }
  }
  chunk.layout.integer = Some(4);
  assert!(chunk.encode(chunk.layout).is_err());
  Ok(())
}

#[test]
fn prefixes_count_an_implicit_terminator_separately_from_the_string_tag() -> Result<()> {
  let mut chunk = Chunk::decode(EXAMPLE)?;
  chunk.main.source = vec![b'@', 0, b'x', 0];
  let short = vec![b'a'; 253];
  let mut long = vec![b'b'; 254];
  long[17] = 0;
  let nul = |bytes: &[u8]| [bytes, &[0]].concat();
  chunk.main.constants = vec![
    Constant::String(vec![0]),
    Constant::LongString(nul(&short)),
    Constant::LongString(nul(&long)),
    Constant::String(nul(&long)),
  ];
  let bytes = chunk.encode(chunk.layout)?;
  let compact = [&[20, 254][..], &short].concat();
  let extended = [&[20, 255][..], &255u64.to_le_bytes(), &long].concat();
  for expected in [compact, extended] {
    assert!(bytes.windows(expected.len()).any(|w| w == expected));
  }
  let other = Chunk::decode(&bytes)?;
  assert!(other.main.constants == chunk.main.constants);
  assert_eq!(other.main.source, chunk.main.source);
  assert!(other.main.children[0].source.is_empty());
  assert_eq!(other.encode(other.layout)?, bytes);
  Ok(())
}

#[test]
fn extended_operands_and_reordered_references() -> Result<()> {
  let original = Chunk::decode(EXAMPLE)?;
  let mut shifted = Chunk::decode(EXAMPLE)?;
  let child = &mut shifted.main.children[0];
  child.bindings.as_mut().unwrap().swap(0, 1);
  child.constants.insert(0, Constant::Nil);
  child.code[0] += 1 << 23; // GETTABUP now uses U1
  for pc in [2, 7] {
    child.code[pc] -= 1 << 23; // GETUPVAL now uses U0
  }
  for pc in [0, 1, 4, 6, 8, 10, 11, 12] {
    child.code[pc] += 1 << 14; // constant in C
  }
  assert!(original.matches_after_resolving_references(&shifted));
  shifted.main.children[0].code[1] -= 1 << 14; // IDIV
  assert!(!original.matches_after_resolving_references(&shifted));
  let mut chunk = Chunk::decode(EXAMPLE)?;
  chunk.main.children.clear();
  chunk.main.constants = vec![Constant::Integer(-3)];
  chunk.main.code = vec![
    11 | (1 << 23), // NEWTABLE R0
    2 | (1 << 6),
    46, // LOADKX R1, EXTRAARG K0
    43 | (1 << 23),
    46 | (1 << 6), // SETLIST R0 1, EXTRAARG batch 1
    38 | (2 << 23),
    38 | (1 << 23),
  ];
  assert!(render(&chunk)?.contains("-3"));
  let mut other = Chunk::decode(&chunk.encode(chunk.layout)?)?;
  other.main.constants.insert(0, Constant::Nil);
  other.main.code[2] += 1 << 6;
  assert!(chunk.matches_after_resolving_references(&other));
  other.main.code[4] += 1 << 6;
  assert!(!chunk.matches_after_resolving_references(&other));
  Ok(())
}

#[test]
fn comparisons_distinguish_numeric_subtypes_and_integer_width() -> Result<()> {
  let chunk = Chunk::decode(EXAMPLE)?;
  for width in [true, false] {
    let mut other = Chunk::decode(EXAMPLE)?;
    if width {
      other.layout.integer = Some(4);
    } else {
      other.main.children[0].constants[1] = Constant::Number(2.0f64.to_bits());
    }
    assert!(!chunk.matches_after_resolving_references(&other));
    let comparison = compare_ir(&chunk, &other, OptimizationLevel::Roundtrip);
    assert!(!comparison.indexed_match && !comparison.resolved_match);
  }
  Ok(())
}

#[test]
fn rejects_corrupt_headers_incomplete_chunks_and_malformed_instructions() -> Result<()> {
  for end in 0..EXAMPLE.len() {
    assert!(Chunk::decode(&EXAMPLE[..end]).is_err());
  }
  for pos in 4..=33 {
    let mut corrupt = EXAMPLE.to_vec();
    corrupt[pos] = 0xff;
    assert!(
      Chunk::decode(&corrupt).is_err(),
      "accepted corrupt header at {pos}"
    );
  }
  let mut chunk = Chunk::decode(EXAMPLE)?;
  chunk.main.children[0].version = LuaVersion::Lua52;
  assert!(chunk.encode(chunk.layout).is_err());
  let mut chunk = Chunk::decode(EXAMPLE)?;
  for words in [
    vec![2],
    vec![2, 38],
    vec![43],
    vec![46],
    vec![41, 38],
    vec![42],
    vec![47],
  ] {
    chunk.main.code = words;
    assert!(render(&chunk).is_err());
  }
  Ok(())
}

#[test]
fn declared_but_unused_varargs_keep_the_patch_specific_flag() -> Result<()> {
  let mut chunk = Chunk::decode(EXAMPLE)?;
  // The child uses no varargs. Stock Lua 5.3.2 and 5.3.3 encode its
  // variadic declaration as 2, the other 5.3 compilers use 1.
  for flag in [1, 2] {
    chunk.main.children[0].signature[2] = flag;
    let bytes = chunk.encode(chunk.layout)?;
    let decoded = Chunk::decode(&bytes)?;
    assert_eq!(decoded.main.children[0].signature[2], flag);
    let text = render(&decoded)?;
    assert!(text.contains("function(arg1, ...)"), "{text}");
    assert_eq!(decoded.encode(decoded.layout)?, bytes);
  }
  chunk.main.children[0].signature[2] = 3;
  assert!(render(&chunk).is_err());
  Ok(())
}

#[test]
fn loading_a_dumped_function_only_initializes_the_first_upvalue() -> Result<()> {
  let mut chunk = Chunk::decode(EXAMPLE)?;
  // Loading the child as a standalone function initializes slot zero to
  // the environment. The second binding no longer has a parent frame.
  chunk.main = chunk.main.children.remove(0);
  let bytes = chunk.encode(chunk.layout)?;
  let standalone = Chunk::decode(&bytes)?;
  let source = render(&standalone)?;
  assert!(source.contains("return print("), "{source}");
  assert!(source.contains("local upvalue2"), "{source}");
  assert!(!source.contains("local _ENV"), "{source}");
  Ok(())
}

#[test]
#[ignore = "requires stock luac5.3"]
fn compiler_release_selection_and_exported_layout() -> Result<()> {
  let compiler = std::env::var_os("LUAC53").unwrap_or_else(|| "luac5.3".into());
  let dir = tempfile::tempdir()?;
  let input = dir.path().join("sample.luac");
  let export = dir.path().join("export");
  let original = Chunk::decode(EXAMPLE)?;
  let layout = Layout {
    int: 8,
    instruction: 8,
    size_t: 4,
    little_endian: false,
    ..original.layout
  };
  fs::write(&input, original.encode(layout)?)?;
  let command = |release: &str| {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_deluac"));
    cmd
      .args([
        "--roundtrip",
        "--compare-ir",
        "--require-identical",
        "--lua-version",
        release,
        "--luac",
      ])
      .arg(&compiler);
    cmd
  };
  #[cfg(feature = "lua52")]
  {
    let bad = command("5.2.4")
      .arg("--recompiled-dir")
      .arg(&export)
      .arg(&input)
      .output()?;
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("expected Lua 5.2.4"));
    assert!(!export.exists());
  }
  let report = stock::checked(
    command("5.3.6")
      .arg("--recompiled-dir")
      .arg(&export)
      .arg(&input),
  )?;
  let row: serde_json::Value = serde_json::from_slice(&report)?;
  assert_eq!(row["status"], "identical");
  assert_eq!(row["binary_identical"], true);
  assert_eq!(row["ir"]["indexed_match"], true);
  assert_eq!(row["ir"]["resolved_match"], true);
  let chunk = Chunk::decode(&fs::read(export.join("sample.luac"))?)?;
  assert_eq!(chunk.layout, layout);
  assert_eq!(chunk.main.source, b"sample.luac\0");
  assert!(chunk.main.children[0].source.is_empty());
  assert!(chunk.matches_after_resolving_references(&original));

  let mut narrow = original;
  narrow.layout.integer = Some(4);
  fs::write(&input, narrow.encode(narrow.layout)?)?;
  let different = command("5.3.6").arg(&input).output()?;
  assert!(!different.status.success());
  let row: serde_json::Value = serde_json::from_slice(&different.stdout)?;
  assert_eq!(row["status"], "different_number_model");
  assert_eq!(row["binary_identical"], true);
  assert_eq!(row["ir"]["indexed_match"], false);
  let second = dir.path().join("narrow");
  let fail = command("5.3.6")
    .arg("--recompiled-dir")
    .arg(&second)
    .arg(&input)
    .output()?;
  assert!(!fail.status.success());
  assert!(!second.exists());
  Ok(())
}

#[test]
fn verification_requires_a_compatible_compiler() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let input = dir.path().join("sample.luac");
  fs::write(&input, EXAMPLE)?;
  let command = || {
    let mut command = Command::new(env!("CARGO_BIN_EXE_deluac"));
    command.env("PATH", dir.path());
    command
  };
  let source = stock::checked(command().arg(&input))?;
  assert!(String::from_utf8(source)?.contains("Verification skipped"));
  let solve = command().args(["--solve"]).arg(&input).output()?;
  assert!(!solve.status.success());
  assert!(String::from_utf8(solve.stderr)?.contains("luac5.3"));
  #[cfg(feature = "lua51")]
  {
    let wrong = command()
      .args(["--roundtrip", "--lua-version", "5.1.5"])
      .arg(&input)
      .output()?;
    assert!(!wrong.status.success());
    let row: serde_json::Value = serde_json::from_slice(&wrong.stdout)?;
    assert_eq!(row["status"], "error");
    assert!(row["error"].as_str().unwrap().contains("Lua 5.3 chunk"));
  }
  Ok(())
}

#[test]
#[ignore = "requires stock Lua 5.3.6 and luac5.3"]
fn stock_compiler_and_vm_preserve_evaluation_order_and_scope() -> Result<()> {
  let mut operators = String::new();
  // Both associations of every pair, including operators with equal
  // precedence. Keep the leaves dynamic to prevent constant folding.
  let symbols = [
    "+", "-", "*", "/", "//", "%", "^", "&", "|", "~", "<<", ">>", "..", "<", "==", "and", "or",
  ];
  for op in symbols {
    operators.push_str("local function combine(a,b,c)\n  return ");
    let mut expressions = Vec::new();
    for other in symbols {
      expressions.push(format!("(a {op} b) {other} c"));
      expressions.push(format!("a {op} (b {other} c)"));
    }
    operators.push_str(&expressions.join(", "));
    operators.push_str("\nend\n");
  }
  let mut keys = String::new();
  for limit in [255, 256, 257] {
    let constants = (0..limit)
      .map(|i| i.to_string())
      .collect::<Vec<_>>()
      .join(", ");
    keys.push_str(&format!(
      r#"
local function put(t, b)
  local k = {{{constants}}}
  t[false], t[b] = false, false
end
local t = {{}}
put(t, 42)
print(t[false], t[42])
local function publish(send)
  Payload = 0
  local padding = {{{constants}}}
  Payload = nil
  print(Payload, padding[1])
  Payload = false
  send(Payload)
  local saved = nil
  Payload = saved
  print(4)
end
publish(print)
local function supported(report)
  local padding = {{{constants}}}
  report(Ready and Level == 750 and Mode == 800)
  return padding[1]
end
Ready, Level, Mode = true, 750, 800
supported(print)
"#
    ));
  }
  stock::check(
    "5.3.6",
    &[
      (&operators, true),
      (&keys, true),
      (
        r##"local function describe(...)
  for i = 1, select("#", ...) do
    local x = select(i, ...)
    print(x, math.type(x), 1/x)
  end
end
describe(0, 0.0, -0.0, -3 // 2, -3.0 // 2, 1, 1.0, 0x1.8p+3)
describe(0x8000000000000000, 0x7fffffffffffffff, 0xffffffffffffffff)
describe(1e999, -1e999, 0x1p-1074, 0x1.fffffffffffffp+1023, 9007199254740993)
local a,b = -7,2
describe(a//b, a/b, a%b, a^b, (-2)^b, a<<b, a>>b, ~a, a ~ b)
print(a&b | a<<b, ~a << b - 1, a ~ ~b, a >> -b, a >> 64)"##,
        true,
      ),
      (
        r#"local mt = {}
local function op(name)
  return function(a, b)
    print(name, a.n, b.n)
    return a
  end
end
mt.__band, mt.__bor, mt.__bxor = op("and"), op("or"), op("xor")
mt.__shl, mt.__shr, mt.__bnot, mt.__idiv = op("shl"), op("shr"), op("not"), op("idiv")
local function get(n)
  print("get", n)
  return setmetatable({n=n}, mt)
end
local a,b = get(9),get(3)
local z = ~a & b | a ~ b << a >> get(2) // get(4)
print(z.n)"#,
        true,
      ),
      (
        r#"local function update()
  local x = 19
  local function change()
    x = x ~ 7
    return 2
  end
  local saved = x
  local result = (saved // change()) & (x | change())
  print(x, saved, result, x ~ change())
end
update()"#,
        true,
      ),
      (
        r#"local function choose(a,b,f)
  return (a & (b or f())) and (b & (b or f())) or (b or f())
end
print(choose(12, 6, error))
local bytes = "\0\255\u{1f984}\0"
local text = "a string that is longer than forty bytes and has an embedded \0"
print(#bytes, string.byte(bytes,1,#bytes), #text, text)"#,
        true,
      ),
      (
        r#"local function visit(start, limit, step)
  local pass = 0
  if step == -1 then goto body end
  ::again::
  pass = pass + 1
  if pass == 2 then return end
  ::body::
  for i = start, limit, step do
    print(math.type(i), i, (-2) ^ i, ~i, i // 2)
    if step == 0 then break end
  end
  if pass == 0 then return end
  goto again
end
visit(1, 3.5, 1)
visit("1", "2", 1)
visit(1, 2, "1")
visit(1, 2, 1.0)
visit(3, 0.1, -1)
visit(2, 2.1, 0)
visit(1, -1e999, 1)
visit(1, 1e999, -1)"#,
        false,
      ),
    ],
  )
}
