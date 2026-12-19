#![cfg(any(feature = "lua54", feature = "lua55"))]

mod stock;

use anyhow::Result;
use deluac_core::listing::listing;
use deluac_core::{Chunk, Constant, Layout, LuaVersion, UpvalueBinding};
use deluac_decompiler::source::{render_source, OptimizationLevel};
use std::fs;
use std::process::Command;

// Stock Lua 5.4.9, stripped.
// local n <const> = ...
// return function(x)
//   return n - x, 3 << x, x >> -2, x / 1.25, -1234567890123
// end
#[cfg(feature = "lua54")]
const LUA54: &[u8] = b"\
\x1b\x4c\x75\x61\x54\x00\x19\x93\x0d\x0a\x1a\x0a\x04\x08\x08\x78\
\x56\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x28\x77\x40\x01\
\x80\x80\x80\x00\x01\x02\x85\x51\x00\x00\x00\x50\x00\x00\x02\xcf\
\x00\x00\x00\xc6\x80\x02\x01\xc6\x80\x01\x01\x80\x81\x01\x00\x00\
\x81\x80\x82\x84\x01\x00\x06\x8c\x89\x00\x00\x00\xa3\x00\x01\x00\
\xae\x00\x00\x07\x21\x01\x00\x82\x2f\x80\x82\x10\xa0\x01\x00\x7d\
\x2f\x00\x7d\x11\x1b\x02\x00\x00\x30\x00\x00\x0b\x83\x82\x00\x00\
\xc6\x00\x06\x00\xc7\x00\x01\x00\x82\x13\x00\x00\x00\x00\x00\x00\
\xf4\x3f\x03\x35\xfb\x04\x8e\xe0\xfe\xff\xff\x81\x01\x00\x01\x80\
\x80\x80\x80\x80\x80\x80\x80\x80";

// Stock Lua 5.5.1, stripped.
// global result = ...
// return function(...args)
//   return result, args[1], args.n, 3 << args[2], -1234567890123, ...
// end
#[cfg(feature = "lua55")]
const LUA55: &[u8] = b"\
\x1b\x4c\x75\x61\x55\x00\x19\x93\x0d\x0a\x1a\x0a\x04\x88\xa9\xff\
\xff\x04\x78\x56\x34\x12\x08\x88\xa9\xff\xff\xff\xff\xff\xff\x08\
\x00\x00\x00\x00\x00\x28\x77\xc0\x01\x00\x00\x00\x01\x02\x08\x00\
\x53\x00\x00\x00\x50\x00\x00\x02\x8b\x00\x00\x00\xd2\x80\x00\x00\
\x0f\x00\x00\x00\x4f\x00\x00\x00\x46\x00\x02\x01\x46\x00\x01\x01\
\x01\x04\x07\x72\x65\x73\x75\x6c\x74\x00\x01\x01\x00\x00\x01\x02\
\x04\x00\x01\x07\x0e\x00\x00\x00\x53\x00\x00\x00\x8b\x00\x00\x00\
\x01\x01\x00\x80\x51\x01\x00\x02\x83\x81\x00\x00\xd1\x01\x00\x03\
\x01\x82\x00\x80\x51\x02\x00\x04\x20\x02\x04\x82\x2f\x82\x82\x10\
\x83\x02\x01\x00\x50\x03\x00\x00\xc6\x00\x00\x01\xc6\x00\x01\x01\
\x03\x04\x00\x01\x04\x02\x6e\x00\x03\xc7\xee\x9f\xd8\x93\x15\x01\
\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";

const EXAMPLES: &[(&[u8], LuaVersion)] = &[
  #[cfg(feature = "lua54")]
  (LUA54, LuaVersion::Lua54),
  #[cfg(feature = "lua55")]
  (LUA55, LuaVersion::Lua55),
];

fn render(chunk: &Chunk) -> Result<String> {
  let mut source = Vec::new();
  render_source(chunk, &mut source, OptimizationLevel::Roundtrip)?;
  Ok(String::from_utf8(source)?)
}

#[test]
fn stock_chunks_keep_operands_and_capture_kinds() -> Result<()> {
  for &(bytes, version) in EXAMPLES {
    let ops = if version == LuaVersion::Lua54 {
      ["SHLI", "SHRI", "MMBIN", "MMBINI", "MMBINK"]
    } else {
      ["ERRNNIL", "GETVARG", "SHLI", "VARARGPREP", "VARARG"]
    };
    let chunk = Chunk::decode(bytes)?;
    assert_eq!(chunk.version(), version);
    assert_eq!(Layout::parse(bytes)?, chunk.layout);
    assert_eq!(chunk.encode(chunk.layout)?, bytes);
    let child = &chunk.main.children[0];
    assert_eq!(child.version(), version);
    assert!(child.upvalues.is_empty());
    assert!(child.constants.last() == Some(&Constant::Integer(-1234567890123)));
    let mut listing_text = Vec::new();
    listing(&chunk, None, &mut listing_text)?;
    let text = String::from_utf8(listing_text)?;
    for name in ops {
      assert!(text.split_whitespace().any(|op| op == name), "{text}");
    }
    let source = render(&chunk)?;
    assert!(
      source.contains("3 << ") && source.contains("-1234567890123"),
      "{source}"
    );
    if version == LuaVersion::Lua54 {
      assert_eq!(
        child.bindings.as_deref(),
        Some([UpvalueBinding::Stack(0)].as_slice())
      );
      assert_eq!(child.upvalue_kinds, [1]);
      assert!(child.constants[0] == Constant::Number(1.25f64.to_bits()));
      assert!(
        source.contains(" <const> = ...") && source.contains(" >> -2"),
        "{source}"
      );
    } else {
      assert_eq!(
        child.bindings.as_deref(),
        Some([UpvalueBinding::Outer(0)].as_slice())
      );
      assert_eq!(child.upvalue_kinds, [0]);
      assert!(
        source.contains("global result = ...")
          && source.contains("function(...")
          && source.contains(".n,"),
        "{source}"
      );
      assert!(child.constants[0] == chunk.main.constants[0]);
      assert_eq!(bytes.windows(6).filter(|w| *w == b"result").count(), 1);
    }
    let mut changed = Chunk::decode(bytes)?;
    changed.main.children[0].upvalue_kinds[0] ^= 1;
    assert!(!chunk.matches_after_resolving_references(&changed));
    #[cfg(feature = "lua51")]
    assert!(deluac_vm::adapt_bytecode(&deluac_vm::Lua::new(), bytes).is_err());
  }
  Ok(())
}

#[test]
fn modern_layouts_transcode_constants_and_compressed_debug_information() -> Result<()> {
  for &(bytes, _) in EXAMPLES {
    for width in [4, 8] {
      let mut chunk = Chunk::decode(bytes)?;
      let source = Layout {
        integer: Some(width),
        number: width,
        ..chunk.layout
      };
      chunk.layout = source;
      let child = &mut chunk.main.children[0];
      let (lo, hi, f) = if width == 4 {
        (
          i64::from(i32::MIN),
          i64::from(i32::MAX),
          u64::from(0.5f32.to_bits()),
        )
      } else {
        (i64::MIN, i64::MAX, 0.5f64.to_bits())
      };
      child.constants = vec![
        Constant::Nil,
        Constant::Bool(false),
        Constant::Bool(true),
        Constant::Number(f),
        Constant::Integer(lo),
        Constant::Integer(hi),
      ];
      child.lines = vec![3; child.code.len()];
      child.lines[..5].copy_from_slice(&[1, 128, 256, 128, 3]);
      child.line_anchors = vec![1, 2, 3];
      child.source = vec![b'x'; 300];
      child.source.push(0);
      chunk.main.source = child.source.clone();
      child.locals = vec![(b"repeated\0".to_vec(), 0, 3)];
      child.upvalues = vec![b"repeated\0".to_vec()];
      let original = chunk.encode(source)?;
      let alternate = Layout {
        little_endian: false,
        instruction: 8,
        ..source
      };
      let decoded = Chunk::decode(&chunk.encode(alternate)?)?;
      assert_eq!(decoded.layout, alternate);
      let actual = &decoded.main.children[0];
      assert!(actual.constants == chunk.main.children[0].constants);
      assert_eq!(actual.lines, chunk.main.children[0].lines);
      assert_eq!(actual.line_anchors, [1, 2, 3]);
      assert_eq!(actual.locals[0].0, actual.upvalues[0]);
      assert_eq!(decoded.encode(source)?, original);
      assert!(chunk
        .encode(Layout {
          integer: Some(12 - width),
          ..source
        })
        .is_err());
    }
  }
  Ok(())
}

#[test]
fn long_line_tables_keep_periodic_and_explicit_anchors() -> Result<()> {
  for &(bytes, _) in EXAMPLES {
    let mut chunk = Chunk::decode(bytes)?;
    let f = &mut chunk.main;
    f.code.resize(300, 0);
    f.lines = vec![1; 300];
    f.lines[5..].fill(800);
    f.line_anchors = vec![16];
    let encoded = chunk.encode(chunk.layout)?;
    let decoded = Chunk::decode(&encoded)?;
    assert_eq!(decoded.main.line_anchors, [5, 16, 144, 272]);
    assert_eq!(decoded.main.lines, chunk.main.lines);
    assert_eq!(decoded.encode(chunk.layout)?, encoded);
    for invalid in [vec![300], vec![16, 8], vec![1, 1]] {
      chunk.main.line_anchors = invalid;
      assert!(chunk.encode(chunk.layout).is_err());
    }
  }
  Ok(())
}

#[test]
fn malformed_headers_counts_and_instruction_pairs_are_rejected() -> Result<()> {
  for &(bytes, version) in EXAMPLES {
    let (header, extra, continuation) = if version == LuaVersion::Lua54 {
      (31, 82, 127)
    } else {
      (40, 84, 255)
    };
    for end in 0..bytes.len() {
      assert!(Chunk::decode(&bytes[..end]).is_err(), "truncated at {end}");
    }
    for pos in 4..=header {
      let mut altered = bytes.to_vec();
      altered[pos] ^= 0x80;
      assert!(
        Chunk::decode(&altered).is_err(),
        "accepted corrupt header at {pos}"
      );
    }
    let mut invalid = bytes.to_vec();
    invalid.splice(header + 1..header + 2, [continuation; 11]);
    assert!(Chunk::decode(&invalid).is_err());
    let mut chunk = Chunk::decode(bytes)?;
    for words in [
      vec![127],
      vec![4],
      vec![4, 0],
      vec![extra],
      vec![19],
      vec![78 | (1 << 15)],
      vec![21],
      vec![21, 0],
      vec![46],
      vec![76],
      vec![77],
      vec![56],
    ] {
      chunk.main.code = words;
      assert!(
        render(&chunk).is_err(),
        "accepted malformed code {:?}",
        chunk.main.code
      );
    }
    chunk.main.upvalue_kinds.clear();
    assert!(chunk.encode(chunk.layout).is_err());
  }
  #[cfg(feature = "lua55")]
  {
    let mut invalid = LUA55.to_vec();
    invalid[47] = 1;
    assert!(Chunk::decode(&invalid).is_err());
    let mut invalid = LUA55.to_vec();
    let repeated = invalid.windows(4).position(|w| w == [3, 4, 0, 1]).unwrap();
    invalid[repeated + 3] = 127;
    assert!(Chunk::decode(&invalid).is_err());
  }
  Ok(())
}

#[test]
fn the_chunk_selects_the_dialect_even_without_a_compiler() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let path = dir.path().join("example.luac");
  for &(bytes, dialect) in EXAMPLES {
    fs::write(&path, bytes)?;
    let run = |args: &[&str]| {
      Command::new(env!("CARGO_BIN_EXE_deluac"))
        .env("PATH", dir.path())
        .args(args)
        .arg(&path)
        .output()
    };
    let output = run(&[])?;
    let text = String::from_utf8(output.stdout)?;
    assert!(output.status.success() && text.contains("Verification skipped"));
    assert!(text.contains(&format!("Reconstructed Lua {dialect}")));
    let solve = run(&["--solve"])?;
    assert!(!solve.status.success());
    assert!(String::from_utf8(solve.stderr)?.contains(&format!("luac{dialect}")));
    #[cfg(feature = "lua51")]
    {
      let mismatched = run(&["--roundtrip", "--lua-version", "5.1.5"])?;
      assert!(!mismatched.status.success());
      let row: serde_json::Value = serde_json::from_slice(&mismatched.stdout)?;
      assert_eq!(row["status"], "error");
      assert!(row["error"]
        .as_str()
        .unwrap()
        .contains(&format!("Lua {dialect} chunk")));
    }
  }
  Ok(())
}

#[cfg(all(feature = "lua54", feature = "lua55"))]
#[test]
#[ignore = "requires both luac5.4 and luac5.5 on PATH"]
fn mixed_tree_selects_compilers_and_exports_each_original_layout() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let input = dir.path().join("input");
  let export = dir.path().join("output");
  fs::create_dir(&input)?;
  let fixtures = [("a.luac", LUA54, "5.4.9"), ("b.luac", LUA55, "5.5.1")];
  for (name, bytes, _) in fixtures {
    let chunk = Chunk::decode(bytes)?;
    let layout = Layout {
      little_endian: false,
      instruction: 8,
      ..chunk.layout
    };
    fs::write(input.join(name), chunk.encode(layout)?)?;
  }
  fs::write(input.join("asset.txt"), b"copy me")?;
  let report = stock::checked(
    Command::new(env!("CARGO_BIN_EXE_deluac"))
      .args([
        "--roundtrip",
        "--compare-ir",
        "--require-identical",
        "--recompiled-dir",
      ])
      .arg(&export)
      .arg(&input),
  )?;
  let rows = serde_json::Deserializer::from_slice(&report)
    .into_iter::<serde_json::Value>()
    .collect::<Result<Vec<_>, _>>()?;
  assert_eq!(rows.len(), fixtures.len());
  for (name, _, release) in fixtures {
    let row = rows.iter().find(|row| row["path"] == name).unwrap();
    assert_eq!(row["status"], "identical");
    assert_eq!(row["binary_identical"], true);
    assert_eq!(row["ir"]["resolved_match"], true);
    assert!(row["compiler"].as_str().unwrap().contains(release));
    let original = Chunk::decode(&fs::read(input.join(name))?)?;
    let recompiled = Chunk::decode(&fs::read(export.join(name))?)?;
    assert_eq!(original.layout, recompiled.layout);
    assert!(original.matches_after_resolving_references(&recompiled));
  }
  assert_eq!(fs::read(export.join("asset.txt"))?, b"copy me");
  Ok(())
}

// Exercise both kinds of early exit, successful and exceptional cleanup,
// and a back edge that crosses a to-be-closed declaration.
const MODERN: &[(&str, bool)] = &[
  // Both kinds of close can change a captured local. A copied return
  // must still publish the value taken before the close.
  (
    r#"local function make(close, open)
  local value = open(2)
  local handle <close> = close(function() value = 33 end)
  local copy = value
  return copy
end
local function closer(fn)
  return setmetatable({}, {__close = fn})
end
local function loop(close, open)
  local value = open(3)
  for i in function() return 1 end, nil, nil, close(function() value = 17 end) do
    local copy = value
    return copy
  end
end
local function open(n) return n, 44 end
print(make(closer, open), loop(closer, open))"#,
    true,
  ),
  // The close on each repeat edge must precede the call following
  // the loop. The early goto also closes the current outer resource.
  (
    r#"local function open(i)
  return setmetatable({i}, {__close = function(t) print("close", t[1]) end})
end
local function run(probe, emit, skip)
  local i = 0
  while i < 3 do
    i = i + 1
    local outer <close> = open(i)
    local j = 0
    repeat
      j = j + 1
      local inner <close> = open(j + 10)
      if skip then
        goto step
      elseif probe(4, false) then
        return i, j
      end
      emit(j)
    until probe(3, j) == 2
    emit(i)
    ::step::
  end
end
local function probe(_, v) return v end
run(probe, print, false)
run(probe, print, true)"#,
    false,
  ),
  // The enclosing binding is closed on every path to the latch,
  // including an early goto before the closing alternative.
  (
    r#"local function run(skip)
  local saved = {}
  for i = 1, 3 do
    local item = {id = i}
    saved[i] = function() return item.id end
    if skip then goto next end
    if i == 1 then goto next else
      local w <close> = setmetatable({}, {__close = function() print("closing", item.id) end})
      print(item.id)
    end
    ::next::
  end
  return saved[1](), saved[2](), saved[3]()
end
print(run(true))
print(run(false))"#,
    true,
  ),
  // An empty then arm can also jump to the implicit return. The
  // short-circuit tests enter the same join without leaving a loop.
  (
    r#"local function empty(flag, value)
  if flag and true or false then
  else
    return value
  end
end
print(empty(false, 8))
print(empty(true, 9))"#,
    true,
  ),
  // One goto skips the declaration and the other leaves its scope.
  // Preserve the intervening block even though neither path enters it.
  (
    r#"local function bypass(token)
  do
    goto finish
    local resource <close> = token
    goto finish
  end
  ::finish::
end
print(pcall(bypass, 42))"#,
    true,
  ),
  // A close at slot zero can be followed by a jump over an else
  // arm. The jumps in the loop also skip ordinary else arms.
  (
    r#"local flag, saved
local function choose()
  if flag then
    local item = 7
    saved = function() return item end
  else
    print("none")
  end
end
choose()
flag = true
choose()
assert(saved() == 7)

local function count(flags)
  local n = 0
  while true do
    if flags[n + 1] then
      n = n + 1
      if flags[n] == 1 then
        print(n)
      elseif flags[n] == 2 then
        if not flags[n + 1] then break end
      else
        break
      end
    else
      break
    end
  end
end
count({1, 2, 1, 3})
count({1, 2})"#,
    true,
  ),
  // Both gotos skip the loop's CLOSE. The other branch still
  // reaches it and creates a fresh captured value on each trip.
  (
    r#"local saved = {}
local function run(leave, skip)
  local i = 0
  do
    while i < 2 do
      i = i + 1
      local value = i
      saved[i] = function() return value end
      if not leave then
        if skip then goto done end
        print(0)
      else
        print(i)
        goto done
      end
    end
    print(1)
    ::done::
  end
  print(i + 2)
end
run(false, false)
assert(saved[1]() == 1 and saved[2]() == 2)
run(true, false)
run(false, true)"#,
    true,
  ),
  // The two jumps close the same slot at different labels. A
  // temporary left in scope at the first label delays its finalizer.
  (
    r#"local function open(i)
  return setmetatable({id=i}, {__close=function(t) print("close", t.id) end})
end
local function walk(skip, stop)
  for i = 1, 3 do
    local resource <close> = open(i)
    if i == 1 and skip then
      print(resource.id)
      goto step
    end
    if i == 2 then
      local nested <close> = open(-i)
      print(nested.id)
      if stop then break end
      goto done
    end
    print(i * 10)
    ::step::
  end
  ::done::
end
walk(true, false)
walk(false, true)
local function select_item(skip)
  for _, i in ipairs({1, 2, 3}) do
    if i < 3 then
      local item <close> = open(i)
      print(item.id)
      if skip then goto step end
      goto done
    end
    print(100 + i)
    ::step::
  end
  ::done::
end
select_item(true)
select_item(false)"#,
    true,
  ),
  (
    r#"local function run(skip, stop, probe, open, ...)
  for _, i in ipairs({1, 2, 3}) do
    if probe(1, skip) then
      local first <close> = open(i)
      print(first.id)
      goto step
    end
    if probe(2, stop) then
      local second <close> = open(-i)
      print(second.id)
      goto leave
    end
    if skip then return 7, i, ... end
    ::step::
  end
  ::leave::
  return 8
end
local function probe(_, value) return value end
local function open(i)
  return setmetatable({id = i}, {__close = function(t) print("closed", t.id) end})
end
print(run(true, false, probe, open))
print(run(false, true, probe, open))
print(run(false, false, probe, open))"#,
    true,
  ),
  // Two jumps can reach the same label through different CLOSEs.
  // Observe both the close order and the bindings kept by either arm.
  (
    r#"local function open(i)
  return setmetatable({id = i}, {__close = function(t) print("closed", t.id) end})
end
local saved = {}
for i = 1, 4 do
  local item <close> = open(i)
  if i == 1 then goto step end
  if i == 3 then goto step end
  if i == 4 then
    local copy = item.id
    saved[i] = function() return copy end
  else
    saved[i] = function() return item.id end
  end
  ::step::
end
print(saved[2](), saved[4]())"#,
    true,
  ),
  // The first failed call jumps through the goto after the second call.
  (
    r#"local n = 0
local function ready(x)
  print(n, x)
  return n > x
end
::again::
n = n + 1
if not (ready(1) and ready(2)) then goto again end
print(n)"#,
    true,
  ),
  // Two transfers share a label. Only the second leaves a local behind.
  (
    r#"local function acc(n)
  local sum = 0
  ::again::
  for i=1,n do sum=sum+i end
  if sum < 10 then goto again end
  local extra = n + 3
  if not (extra < sum and sum > n+8) then goto again end
end
acc(2)"#,
    true,
  ),
  // An explicit jump out of an infinite loop precedes its unused back edge.
  (
    r#"local function visit(limit)
  local n = 0
  while true do
    n = n + 1
    if n > 1 then
      print(n)
      if n == limit then goto done end
    end
  end
  ::done::
end
visit(4)"#,
    true,
  ),
  // The inner break can be threaded through the outer loop's back edge.
  (
    r#"local n = 0
while true do
  n = n + 1
  if n > 2 then break end
  for k = 1,4 do
    if k > n then break end
    print(n,k)
  end
end
print(n)"#,
    true,
  ),
  // The final close surrounds two shorter frames. Each starts with
  // a closure in the same slot later captured by finish.
  (
    r#"local result = 11
do
  local n = 3
  local function read() return n end
  if read() then local seed = 1 print(seed) end
  do
    local function first() return 2 end
    local ok, v = pcall(first)
    print(ok, v)
  end
  do
    local function second() return 5 end
    local ok, v = pcall(second)
    print(ok, v)
  end
  local x, y, z = 3, 6, 7
  local function finish() return x, z, n end
  print(finish())
  return result
end"#,
    true,
  ),
  // One LOADNIL initializes locals on opposite sides of the boundary.
  (
    r#"local shared
do
  local current
  current = function() return current end
  shared = current
  print(shared() == current)
  return current
end"#,
    true,
  ),
  (
    r#"local left, right
do
  local x,y=11,7
  local temp=3
  left = function() return y+x end
  do
    local x = 13
    right = function() return x-y end
  end
end
print(left(), right())"#,
    true,
  ),
  (
    r#"local i, t, j = 1, {}, 3
local function fill() i, t[i], t[j], t[i+j] = 7, i, j, 12 end
fill()
print(i, t[1], t[3], t[4])"#,
    true,
  ),
  (
    r#"local x = 0
named = x
x = 1
print(named, x)"#,
    true,
  ),
  (
    r#"local function test()
  do local a,b,c end
  local x, y = 1, 2
  return
end
test()"#,
    true,
  ),
  // EQK, EQI and arithmetic can load one literal into a register.
  // Keep genuine updates separate from operations the compiler leaves intact.
  (
    r#"if 300000.0 == 1 then print("no") end
if "first" ~= "second" then print("yes") end
print(9 // 40.0, 3.0 ^ -2048, 1.0 - 1.0, 1.0 == 1)
local n = 0
n = n + 1
print(n)"#,
    true,
  ),
  // Test the current iteration before closing its token. The break also
  // has to close the last token before the next statement runs.
  (
    r#"local closed = 0
local function acquire(index)
  return setmetatable({ index }, { __close = function(t) closed = t[1] end })
end
local function finished(token)
  assert(closed == token[1] - 1)
  return token[1] == 3
end
local i = 0
while true do
  i = i + 1
  local token <close> = acquire(i)
  if finished(token) then break end
end
assert(closed == 3)
print(closed)"#,
    true,
  ),
  // A to-be-closed local can be above the block's first slot. Its
  // close follows the label close, and must run on both paths.
  (
    r#"local function acquire(i)
  return setmetatable({i}, {__close = function(t) print("close", t[1]) end})
end
local f = {}
for i, v in ipairs({1, 2, 3}) do
  local enabled = v < 3
  local handle <close> = acquire(i)
  if enabled then
    local n = v
    f[i] = function() return n end
    if i == 2 then goto step end
  end
  local x = -1
  ::step::
end
print(f[1](), f[2]())"#,
    true,
  ),
  // Jumping to the first of two CLOSEs still ends the lower
  // binding. Each closure must keep its own iteration's value.
  (
    r#"local function walk(skip, next_step, stop, save, open, a, b, c)
  local i = 0
  while i < 3 do
    i = i + 1
    if skip then goto step end
    local x = i
    local f <close> = open(i)
    save(function() return x end)
    local j = 0
    while j < 2 do
      j = j + 1
      local y <close> = open(j + 10)
      if j == 1 and next_step.x then
        print(j)
        goto step
      end
      if stop then break end
    end
    ::step::
  end
  print(9)
  return a, b, c
end
local function open(i)
  return setmetatable({i}, {__close = function(t) print(t[1]) end})
end
for _, flag in ipairs({true, false}) do
  local saved = {}
  local function save(f) saved[#saved + 1] = f end
  walk(false, {x = flag}, false, save, open)
  assert(#saved == 3)
  for i, f in ipairs(saved) do assert(f() == i) end
end"#,
    true,
  ),
  // A captured local can stay open when the goto bypasses the arm's
  // CLOSE. Escaping closures observe writes by subsequent iterations.
  // Compare with each release's own VM because their close edges differ.
  (
    r#"local function walk(rows, save)
  local names, results = {}, {}
  for _, row in ipairs(rows) do
    if row.ignore then goto step end
    if row.mark then
      local seen
      save(function(value)
        if value then seen = value end
        return seen
      end, row.mark)
      if seen then goto step end
    end
    if row.stop then goto step end
    local name = row.name
    if name then names[name]=true end
    ::step::
  end
  return names, results
end
local log={}
local names=walk({{mark="one"}, {mark="two"}, {name="last"}},function(read,value)
  log[#log+1]=read
  read(value)
end)
print(log[1](), log[2](), names.last)"#,
    true,
  ),
  // The false edge skips the goto and the jump over the else.
  (
    r##"local function find(items)
  local total = 0
  for i, item in ipairs(items) do
    local delta
    if item.x then
      delta = item.x - 2
      if delta == 0 and i > 1 then goto continue end
    else
      delta = 1
    end
    total = total + delta
    ::continue::
  end
  return total
end
print(find({{}, {x=2}, {x=6}}))"##,
    true,
  ),
  // A guard at the end of an elseif can jump through its final goto.
  (
    r##"local function walk(items)
  for _, step in pairs(items) do
    if step == 1 then
      print("step")
    elseif step == 2 then
      if items.flag then print(step) end
      goto continue
    elseif step == 3 then
      print("three")
    end
    print("done")
    ::continue::
  end
end
walk({1, 2, 3})"##,
    true,
  ),
  // The inner loop exit and a label inside the final branch share a CLOSE.
  (
    r##"local function visit(groups)
  for _, group in ipairs(groups) do
    if group then
      if not group.list then goto continue end
      local list = group.list
      for i = 1, 3 do
        local row = list[i]
        if not row then goto continue end
        for _, x in ipairs(row) do
          if x == 2 then print(x) goto continue end
        end
      end
      ::continue::
    end
  end
end
visit({{list={{1}, {2}}}, {}})"##,
    true,
  ),
  // An explicit goto identifies earlier jumps threaded through the latch.
  (
    r##"local function loop(get)
  local i = 0
  while i < 3 do
    i = i + 1
    do
      local x, err = get(i)
      if not x then print(err) goto continue end
    end
    do
      local ok, err = get(i+1)
      if not ok then print(err) goto continue end
    end
    local v = get(i+2)
    if not v then goto continue end
    print(v)
    ::continue::
  end
end
loop(function(n) return n > 2 and n, "err" end)"##,
    true,
  ),
  // The operand after a continue guard starts above its tested local.
  (
    r##"local function visit(items, max)
  for _, item in ipairs(items) do
    repeat
      if item.off then break end
      local required = item.width or 0
      if required > max then break end
      local text = tostring(item.name)
      if text then print(text) end
    until true
  end
end
visit({{name="one"}, {width=9}}, 4)"##,
    true,
  ),
  // A closure captures only the second result above a closing label.
  (
    r##"local function loop(next_value)
  local i = 0
  while i < 4 do
    i = i + 1
    local ok, data = pcall(next_value, i)
    if not ok then print("failed") goto continue end
    if not data or not data.n then print("empty") goto continue end
    local function read() return data.n end
    print(read())
    ::continue::
  end
end
loop(function(i)
  if i == 1 then error("skip") end
  if i > 2 then return {n=i} end
end)"##,
    true,
  ),
  // A later recursive closure reuses the slots of the iterator operands.
  (
    r##"local function collect(ctx, flag)
  if ctx.data then
    local map = {}
    for _, v in ipairs(ctx.data.values or {}) do map[v] = true end
    local result
    if flag == 1 then
      result = {ctx.item}
    elseif flag == 2 then
      local seen = {}
      local function walk(v)
        seen[v] = true
        if v.next then walk(v.next) else result = ctx.data.values end
      end
      if ctx.root then walk(ctx.root) end
    end
    for _, item in ipairs(result or {}) do print(map[item]) end
  end
end
collect({root={}, data={values={"x"}}}, 2)"##,
    true,
  ),
  // The inner test initializes a local before the early return.
  (
    r##"local function process(items, choose)
  if #items > 0 then
    local answer = choose(items)
    if answer == 2 then return end
  end
  print("done")
end
process({1, 2}, function(xs) return #xs end)"##,
    true,
  ),
  // RETURN0 marks the end of the parallel assignment frame.
  (
    r##"local function swap(t, a, b)
  t[1], t[2] = b, a
  return
end
local v = {}
swap(v, 2, 3)
print(v[1], v[2])"##,
    true,
  ),
  // The last return can read a local from a nested arm.
  (
    r##"local function run(s, yes)
  if yes then
    local x = s:sub(2)
    x = x:sub(2)
    return x
  end
end
print(run("hello", true))"##,
    true,
  ),
  // A staged key can still own the first slot of a released frame.
  (
    r##"local function write(input, out, value)
  out.a, out[input.key], out.c = input.ok and false or value, input.more and value
  print(out.a)
  out.a, out[input.key], out.c = input.ok and false or value, input.more and value
end
local t = {}
write({key="b", ok=true, more=true}, t, 3)
print(t.a, t.b, t.c)"##,
    true,
  ),
  // A bare return excludes a separate local for the key.
  (
    r##"local store = {}
local function remove(a, b)
  store[a .. b] = nil
  return
end
remove("x", "y")
print(store.xy)"##,
    true,
  ),
  // The upvalue receiver is resolved before a computed key.
  (
    r##"local rows, fmt = {}, {width=math.abs}
local function add(n)
  if n then
    rows["w" .. (fmt.width and fmt.width(n) or 0)] = true
  else
    rows.default = true
  end
end
add(-4)
print(rows.w4)"##,
    true,
  ),
  // An inline fallback can reuse the receiver register.
  (
    r##"local cache, config = {a=4}, {key="a"}
local function select_value()
  local a = config.v or cache[config.key]
  if not a then return end
  print(a)
end
select_value()"##,
    true,
  ),
  // A separate fallback needs a receiver above the local.
  (
    r##"local cache, config = {a=4}, {key="a"}
local function select_value()
  local a = config.v
  if not a then a = cache[config.key] end
  if not a then return end
  print(a)
end
select_value()"##,
    true,
  ),
  // A computed lookup reuses the previous block's register.
  (
    r##"local cache = {x=7}
local function scan(name)
  do
    local tmp = {}
    tmp.key = name
    print(tmp.key)
  end
  do
    local v = cache[name]
    if v then print(v) end
  end
end
scan("x")"##,
    true,
  ),
  // Load the field before pinning the closing local.
  (
    r##"local provider = {guard=setmetatable({}, {__close=function() print("closing") end}), start=print}
local function use()
  provider.start("start")
  local resource <close> = provider.guard
  print("work")
end
use()"##,
    true,
  ),
  // The list flush frees the slot used by the next closure.
  (
    r##"local function make(x)
  local t = {x, name=1, id=2, n=3}
  t.run = function() print(x) end
  return t
end
make(3).run()"##,
    true,
  ),
  // Copying a constructor ends it even with room for another key.
  (
    r##"local function setup(file)
  local t = file.cache
  if t then return t end
  t = {a={}, b={}, c={}, d={}, e={}, f={}}
  t.key = file.key and file.key.id
  return t
end
print(setup({key={id=4}}).key)"##,
    true,
  ),
  // The fallback can already occupy its destination before a break.
  (
    r##"local function find(t, last)
  for i = 1, 3 do
    last = t[i] or last
    break
  end
  return last
end
print(find({}, 4))"##,
    true,
  ),
  // An else containing an inner loop still shares the outer break.
  (
    r##"local function scan(xs)
  for i = 1, #xs do
    if xs[i] then
      if xs[i] > 0 then
        print(i)
      else
        for j = i + 1, #xs do
          if xs[j] > 0 then print(j) break end
        end
      end
      break
    end
  end
end
scan({-1, 1})"##,
    true,
  ),
  // Only the middle result is marked for closing. The other results
  // and the surrounding closing declarations share its scope.
  (
    r#"local function track(x)
  return setmetatable({}, {__close = function() print(x) end})
end
local function pack(x)
  return x, track(x), x + 1
end
do
  local off <close> = false
  local x <close> = track("last")
  local a, b <close>, c = pack(4)
  local none <close> = nil
  print(a, c)
end
print("done")"#,
    true,
  ),
  // The jump closes token before reaching the earlier label.
  (
    r#"local count = 0
goto start
::early:: goto finish
::start::
do
  local token <close> = setmetatable({}, {__close = function() count = count + 1 end})
  if token then goto early end
end
::finish::
print(count)"#,
    true,
  ),
  // The final label names the CLOSE at the end of this block.
  (
    r#"local seen = 0
do
  local function release() seen = seen + 2 end
  goto start
  ::check::
  assert(seen == 2)
  goto done
  ::start::
  local token <close> = setmetatable({}, {__close=release})
  print(seen)
  goto check
  ::done::
end
print(seen)"#,
    true,
  ),
  // An explicit goto closes the capture on its own path.
  (
    r##"local function scan(xs)
  local out = {}
  for i, x in ipairs(xs) do
    if not x then goto continue end
    if x > 0 then
      local v = x
      out[i] = function() return v end
      if v > 2 then goto continue end
    end
    print(i)
    ::continue::
  end
end
scan({1, false, 3})"##,
    true,
  ),
  (
    r##"local function named(x)
  if "string" == type(x) or "number" == type(x) then return x end
end
print(named(42), named(false), named("ok"))"##,
    true,
  ),
  (
    r##"local function choose(input, default)
  local result
  for i = 1, #input do
    if input[i] then
      result = input[i] or default
      break
    end
  end
  return result
end
print(choose({false, 3}, 5))"##,
    true,
  ),
  (
    r##"local function format(x, suffix)
  x = x and suffix or "[" .. suffix .. "]"
  return x
end
print(format("a", "b"), format(nil, "b"))"##,
    true,
  ),
  (
    r##"local t = {}
for _, n in ipairs({1, 2, 3}) do
  if n == 2 then goto next_item end
  local value = n * 2
  t[n] = function() return n, value end
  ::next_item::
end
print(t[1](), t[2], t[3]())"##,
    true,
  ),
  (
    r##"local function collect(n)
  local out = {}
  while n > 0 do
    n = n - 1
    if n % 2 == 0 then goto next_item end
    local s = tostring(n)
    out[#out + 1] = s
    ::next_item::
  end
  return table.concat(out)
end
print(collect(5))"##,
    true,
  ),
  (
    r##"local function scan(items)
  for i = 1, #items do
    local v = items[i]
    if v == 0 or v == 1 then
      break
    elseif v < 0 then
      print("negative")
    else
      print(v)
    end
  end
end
scan({4, -2, 1, 7})"##,
    true,
  ),
  (
    r##"local function join(start, stop)
  if start == stop then
    print("same")
    goto done
  end
  do
    local width = stop - start
    print(width)
  end
  ::done::
  print("done")
end
join(2, 2)
join(1, 3)"##,
    true,
  ),
  (
    r##"local function count(n)
  while n > 0 do
    n = n - 1
    if n > 2 then
      while n > 1 do
        n = n - 2
        if n < 4 then break end
      end
    else
      print(n)
    end
  end
end
count(11)"##,
    true,
  ),
  (
    r##"local handlers = {}
for _, n in ipairs({1, 2, 3}) do
  repeat
    if n == 2 then break end
    local x = n * 3
    handlers[n] = function() return n, x end
  until true
end
print(handlers[1](), handlers[2], handlers[3]())"##,
    true,
  ),
  (
    r#"local function open(tag)
  return setmetatable({tag=tag}, {__close=function(self, err)
    print(self.tag, err or "ok")
  end})
end
local function run(fail)
  local outer <close> = open("outer")
  do
    local inner <close> = open("inner")
    if fail then error("failure", 0) end
  end
  return outer.tag
end
print(pcall(run, true))
print(run(false))"#,
    true,
  ),
  (
    r#"local function sequence(last)
  local resource = setmetatable({}, {__close = function() print("closed") end})
  return function(max, index)
    if index < max then return index + 1, max end
  end, last, 0, resource
end
for i, n in sequence(3) do
  print(i, n)
  if i == 2 then break end
end
for i in sequence(0) do print(i) end"#,
    true,
  ),
  (
    r#"local function pair()
  return 1, setmetatable({}, {__close = function() print("done") end})
end
local a, b <close> = pair()
local c <const> = math.abs(-5)
local function get() return a, b ~= nil, c end
print(get())"#,
    true,
  ),
  (
    r#"local function show(a, b)
  print(a, b)
  return 17
end
local x = setmetatable({}, {
  __add = show, __sub = show, __shl = show, __shr = show, __mul = show,
  __tostring = function() return "x" end
})
print(x-3, 3+x, x+-3, x*1000, 1000*x, x<<3, 2<<x, x>>3, x<<-3, x>>-3)"#,
    true,
  ),
  (
    r#"local max = math.maxinteger
for i=max-1, max do print(i) end
for i=math.mininteger+1, math.mininteger, -1 do print(i) end
for i=1, 2.5 do print(math.type(i),i) end
local function zero(step)
  for i=1,4,step do break end
end
print((pcall(zero, 0)))"#,
    true,
  ),
  (
    r#"local r = {}
local function save(k, v) r[k] = v end
local function key() return "name" end
save(key(), "a")
local function read(row, get) return r[get()], r[row.k], r[1] end
print(read({k="name"}, key))"#,
    true,
  ),
  (
    r#"local function resource(n)
  return setmetatable({n}, {__close=function(x) print("close", x[1]) end})
end
for i=1,3 do
  local h <close> = resource(i)
  if i == 2 then break end
  print(h[1])
end"#,
    true,
  ),
  (
    r#"local n = 0
::again::
do
  local v <close> = setmetatable({n}, {__close=function(x) print(x[1]) end})
  n = n + 1
  if n < 3 then goto again end
end
print(n)"#,
    false,
  ),
  (
    r#"local function f(a)
  local k <const> = a + 1
  local h <close> = setmetatable({}, {__close=function() print(k) end})
  return function() return k, h~=nil end
end
print(f(3)())"#,
    true,
  ),
  (
    r#"local x = math.mininteger
local y = math.maxinteger
print(math.type(0.0), math.type(0), -1.0, x, y)
print(x // 3, x % 3, x & y, x | y, x ~ y, ~x, 1 << 4, x >> 1)
print(2.0^3, 2^-1, math.type(2^3))"#,
    true,
  ),
  (
    r#"for k,v in ipairs({1,2,3}) do
  if v == 2 then goto skip end
  local t = v + 4
  print(k, t)
  ::skip::
end"#,
    true,
  ),
  (
    r#"for i=1,3 do
  if i==3 then goto next_i end
  for k,v in ipairs({3,4}) do
    if v==i+2 then print(v) goto next_i end
    print(i,k)
  end
  print("after")
  ::next_i::
end"#,
    true,
  ),
  (
    r#"local rows = {{},{1,2},{3}}
for _,row in ipairs(rows) do
  if #row == 0 then goto next_row end
  for i,v in ipairs(row) do
    if v == 2 then goto next_row end
    print(i, v)
  end
  print("after")
  ::next_row::
end"#,
    true,
  ),
  // The two forward jumps can look like an empty then arm. Keep
  // the iterator's label so each closure sees its own binding.
  (
    r#"local f = {}
for i, v in ipairs({1, 2, 3}) do
  if v == 2 then goto step end
  local n = v + 10
  f[i] = function() return n end
  ::step::
end
print(f[1](), f[2], f[3]())"#,
    true,
  ),
  // The early transfer closes the loop scope before any capture is created.
  (
    r#"local function visit(items,save)
  for i=1,#items do
    local value = items[i]
    if value == false then goto skip end
    local key = tostring(value)
    save(function() return key end)
    ::skip::
  end
end
visit({1,false,2}, function(read) print(read()) end)"#,
    true,
  ),
  (
    r#"local t = {}
for i=1,4 do
  if i == 1 then goto skip end
  local y = i
  t[i-1] = function() return y end
  if i == 2 then goto skip end
  print(i)
  ::skip::
end
print(t[1](), t[2](), t[3]())"#,
    true,
  ),
  (
    r#"local n = 0
for i = 1, 4 do
  n = n+i
  if i%2 == 0 then goto more end
  n=n*2
  ::more::
end
print(n)"#,
    true,
  ),
  (
    r#"for i=1,5 do
  if i%2 == 0 then goto more end
  if i==5 then break end
  print(i)
  ::more::
end"#,
    true,
  ),
  // Include unstructured exits too. They can require the block
  // interpreter, but still have to match on both VMs.
  (
    r##"local log = {}
local function open(tag)
  return setmetatable({tag}, {__close=function(x) print("close", x[1]) end})
end
local s = 1
::start::
local iter, list = ipairs({10,20})
for i, value in iter, list, 0, open("sequence") do
  log[i] = function() return i, value end
  print(i)
end
s = s - 1
if s>0 then goto start end
print(log[1](), log[2]())"##,
    false,
  ),
  (
    r##"local n = 0
::again::
for i=math.maxinteger-1,math.maxinteger do
  print(i)
  if i==math.maxinteger then break end
end
n = n + 1
if n < 2 then goto again end"##,
    false,
  ),
  (
    r##"local n = 0
::start::
do
  local outer <close> = setmetatable({ "outer" },{__close = function(x, err) print(x[1], err) end})
  local inner <close> = setmetatable({ "inner" },{__close = function(x, err) print(x[1], err) end})
  n = n + 1
  if n < 2 then goto start end
end
print(n)"##,
    false,
  ),
  (
    r##"local function throw()
  local x = 2
  ::start::
  local handle <close> = setmetatable({x}, {__close = function(o,e) print(o[1],e) end})
  if x > 1 then x=x-1 goto start end
  error("bad",0)
end
print(pcall(throw))"##,
    false,
  ),
  (
    r##"local function f(...)
  local n=0
  ::start::
  n=n+1
  if n<2 then goto start end
  return select("#",...),...
end
print(f(1,nil,"a"))"##,
    false,
  ),
  (
    r##"local function find(needle, text)
  local pos = 1
  for n = 1, #needle do
    local c = string.byte(needle, n)
    while pos <= #text do
      local t = string.byte(text, pos)
      pos = pos + 1
      if c == t then goto matched end
    end
    do return end
    ::matched::
  end
  return pos
end
print(find("ab", "xayb"), find("ac", "xayb") == nil)"##,
    false,
  ),
  (
    r##"local t = {1, 2, 3}
local function pop()
  t[#t] = nil
end
local function put(c)
  t[string.byte(c)] = true
end
local function lookup(a, key)
  a = t[key.field]
  return a
end
pop()
put("A")
print(#t, lookup(nil, {field=65}))"##,
    true,
  ),
  (
    r##"local a, b = {}, {}
local t = a
local function key()
  t = b
  return "x"
end
local function test()
  t[key()] = "first"
  t = a
  ;(t)[key()] = "second"
end
test()
print(a.x, b.x)"##,
    true,
  ),
  (
    r##"local function only_if(x)
  if not x then
    return { run = function() return 42 end }
  end
  local a = x[1]
  local b = x[2]
  return { run = function() return a + b end }
end
local function set(t, value)
  local child = t[1]
  child.enabled = value
end
local t = {{}}
set(t, true)
print(only_if().run(), only_if({2, 3}).run(), t[1].enabled)"##,
    true,
  ),
  (
    r##"local function open()
  return setmetatable({}, {__close=function(_, e) print("finish", e) end})
end
local function execute(...)
  local n = 2
  ::start::
  for i, value in next, {...}, nil, open() do
    local function read() return value end
    if n == 1 then error("failed", 0) end
    print(i, read())
    n = n - 1
    goto start
  end
end
print(pcall(execute,"x"))"##,
    false,
  ),
];

fn check_modern(release: &str, extra: &[(&str, bool)]) -> Result<()> {
  let (version, _) = release.rsplit_once('.').unwrap();
  let dir = tempfile::tempdir()?;
  let source = dir.path().join("close.lua");
  fs::write(
    &source,
    r#"
    local flag = ...
    do local x <close> = open() consume(x) end
    if flag then return true else return true end
  "#,
  )?;
  let compiler = std::env::var_os(format!("LUAC{}", version.replace('.', "")))
    .unwrap_or_else(|| format!("luac{version}").into());
  let report = stock::checked(
    Command::new(env!("CARGO_BIN_EXE_deluac"))
      .args([
        "--roundtrip",
        "-O3",
        "--lua-version",
        release,
        "-D",
        version,
        "--luac",
      ])
      .arg(compiler)
      .arg("-s")
      .arg(source),
  )?;
  let row: serde_json::Value = serde_json::from_slice(&report)?;
  assert_eq!(
    row["readability"]["layout_required"],
    serde_json::json!([0])
  );
  assert_eq!(row["readability"]["layout_retries"], serde_json::json!([]));
  assert_eq!(row["readability"]["branches"], 0);
  let mut wide = String::from("for i = 1, 2 do local n = i * 2 print(n) end\n");
  for n in 0..199 {
    wide.push_str(&format!("local n{n} = {n}\n"));
  }
  wide.push_str("print(n0, n198)\n");

  let keys = (0..260)
    .map(|n| format!("'field{n}'"))
    .collect::<Vec<_>>()
    .join(", ");
  let overflow = format!(
    r#"
local function run(obj)
  local padding = {{ {keys} }}
  obj:record(padding[1])
  obj.accepted = true
  obj.removed = nil
  obj.disabled = false
end
local t = {{ record=function(self, x) print(x) end }}
run(t)
print(t.accepted, t.disabled, t.removed)"#
  );
  // In 5.4 the intervening local can raise the label's CLOSE base.
  // The two closures then share a slot across iterations. Compare each
  // form with its own VM, as 5.5 closes the capture on both paths.
  let capture = r#"local saved = {}
for i = 1, 3 do
  if i < 3 then
    local n = i
    saved[i] = function() return n end
    goto step
  end
  ::step::
end
print(saved[1](), saved[2]())"#;
  let intervening = capture.replace("::step::", "local extra = i\n  ::step::");
  let mut cases = extra.to_vec();
  cases.extend([
    // An open return still calls watch with a live frame when a local
    // must be closed after the call. The argument alone cannot keep it alive.
    (
      r#"local weak = setmetatable({}, {__mode='v'})
local function watch(value)
  weak[1] = value
  value = nil
  collectgarbage()
  return weak[1] ~= nil, 2
end
local function run(token, make, inspect)
  local guard <close> = token
  local item = make()
  return inspect(item)
end
local token = setmetatable({}, {__close=function() print('closed') end})
print(run(token, function() return {} end, watch))"#,
      true,
    ),
    (capture, true),
    (intervening.as_str(), true),
    (wide.as_str(), true),
    (overflow.as_str(), true),
    (
      r#"local obj = {
  method_with_a_name_longer_than_a_short_string = function(self, x) print(x) end
}
obj:method_with_a_name_longer_than_a_short_string(1)"#,
      true,
    ),
    // A variable index with the same register arrangement as a method.
    (
      r#"local function advance(current, previous, key)
  previous = current
  current = current[key]
  return current, previous[key]
end
print(advance({n=1}, nil, "n"))"#,
      true,
    ),
  ]);
  stock::check(release, &cases)
}

#[cfg(feature = "lua54")]
#[test]
#[ignore = "requires stock Lua 5.4.9 and luac5.4"]
fn lua54_compiler_and_vm_preserve_scope_and_expression_order() -> Result<()> {
  check_modern("5.4.9", MODERN)
}

#[cfg(feature = "lua55")]
#[test]
#[ignore = "requires stock Lua 5.5.1 and luac5.5"]
fn lua55_compiler_and_vm_preserve_globals_and_vararg_tables() -> Result<()> {
  let mut cases = MODERN.to_vec();
  let keys = (0..260)
    .map(|i| format!("'field{i}'"))
    .collect::<Vec<_>>()
    .join(", ");
  // Only the first name fits in the constant operand. The others
  // require copies of the environment and key before the RHS.
  let wide_globals = format!(
    r#"global *
local first_key = 'early'
local padding = {{ {keys} }}
global early, late, last = first_key, padding[1], #padding
print(early, late, last)"#
  );
  cases.extend([
    (wide_globals.as_str(), true),
    // A checked field lookup is the computed left operand.
    (
      r#"local function apply(box)
  local total = 4
  do
    local _ENV = box
    global score = 2
    local amount = 6
    total = score + amount
  end
  print(box.score, total)
end
apply({})"#,
      true,
    ),
    (
      r#"local env = {}
local function initialize()
  local _ENV = env
  global value = 12
  return value
end
print(initialize(), env.value)
local ok, err = pcall(initialize)
print(ok, err:match("global .*$"))"#,
      true,
    ),
    // The last name has been stored when the middle check fails.
    (
      r#"local function fill(_ENV)
  global first, middle, last = 1, 2, 3
end
local t = {middle = false}
local ok = pcall(fill, t)
print(ok, t.first, t.middle, t.last)"#,
      true,
    ),
    (
      r#"local function run(..._ENV)
  global left, right = 2, 3
  return left, right
end
print(run())"#,
      true,
    ),
    // A child uses its parent's captured table as its lexical environment.
    (
      r#"local function make(t)
  local f
  do
    local _ENV = t
    f = function() global answer = 12 return answer end
  end
  print(f(), t.answer)
end
make({})"#,
      true,
    ),
    // The value on either side of the block can reuse the environment
    // register. Both calls to print outside it need the outer environment.
    (
      r#"local function reuse(t)
  do local x = t.b print(x) end
  do local _ENV = t global a = 15 end
  local y = t.a * 2
  print(y, t.a)
end
reuse({b=4})"#,
      true,
    ),
    (
      r#"local function fill(t)
  local emit = print
  for i = 1, #t do
    do
      local _ENV = t[i]
      global x = i
      emit(x)
    end
    print(t[i].x)
  end
end
fill({{}, {}})"#,
      true,
    ),
    (
      r#"global *
global left, right = 3, 7
global function sum()
  return left + right
end
print(sum())
left = 12
print(sum())"#,
      true,
    ),
    (
      r#"local function read(head, ...args)
  return args[1], args.n, args[head], ...
end
local function change(...args)
  args[1] = 33
  args.n = 4
  return args.n, ...
end
print(read(3, 1, nil, 9))
print(change(4, nil, 3))"#,
      true,
    ),
    (
      r#"local function delay(...items)
  return function() return items.n, items[2] end
end
print(delay(1,"two",nil)())"#,
      true,
    ),
    (
      r#"local t = {key = 12}
function t.collect(self, head, ...items)
  return self.key, head, items.n, items[head], ...
end
print(t:collect(3, 7, nil, 9))"#,
      true,
    ),
    (
      r#"global *
local function set()
  global once = 42
  return once
end
print(set())
print((pcall(set)))"#,
      true,
    ),
  ]);
  check_modern("5.5.1", &cases)
}
