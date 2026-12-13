use anyhow::{ensure, Result};
use deluac::func::{Chunk, Constant, Layout, LuaVersion, UpvalueBinding};
use deluac::listing::listing;
use deluac::source::{
  compare_ir, reconstruct, render_source, write_verified_source, OptimizationLevel,
};
use std::fs;
use std::path::Path;
use std::process::Command;

// Stock Lua 5.2.4, stripped. The child captures the environment and n.
// local n = ...
// return function(x) return print(x, n) end
const EXAMPLE: &[u8] = b"\
\x1bLua\x52\x00\x01\x04\x08\x04\x08\x00\x19\x93\r\n\x1a\n\
\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x02\x04\x00\x00\x00\
\x26\x00\x00\x01\x65\x00\x00\x00\x5f\x00\x00\x01\x1f\x00\x80\x00\
\x00\x00\x00\x00\x01\x00\x00\x00\x02\x00\x00\x00\x04\x00\x00\x00\
\x01\x00\x04\x06\x00\x00\x00\x46\x00\x40\x00\x80\x00\x00\x00\
\xc5\x00\x80\x00\x5e\x00\x80\x01\x5f\x00\x00\x00\x1f\x00\x80\x00\
\x01\x00\x00\x00\x04\x06\x00\x00\x00\x00\x00\x00\x00print\x00\
\x00\x00\x00\x00\x02\x00\x00\x00\x00\x00\x01\x00\
\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\
\x01\x00\x00\x00\x01\x00\
\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";

#[test]
fn stripped_bindings_and_layout_roundtrip() -> Result<()> {
  let chunk = Chunk::decode(EXAMPLE)?;
  assert_eq!(chunk.version(), LuaVersion::Lua52);
  assert_eq!(chunk.main.signature, [1, 0, 1, 2]);
  let child = &chunk.main.children[0];
  assert!(child.upvalues.is_empty());
  assert_eq!(
    child.bindings.as_deref(),
    Some([UpvalueBinding::Outer(0), UpvalueBinding::Stack(0)].as_slice())
  );
  assert_eq!(chunk.encode(chunk.layout)?, EXAMPLE);
  let alternate = Layout {
    little_endian: false,
    size_t: 4,
    int: 8,
    instruction: 8,
    ..chunk.layout
  };
  let converted = Chunk::decode(&chunk.encode(alternate)?)?;
  assert_eq!(converted.encode(chunk.layout)?, EXAMPLE);
  let mut text = Vec::new();
  listing(&converted, None, &mut text)?;
  let text = String::from_utf8(text)?;
  assert!(text.starts_with("Lua 5.2 "));
  assert!(text.contains("U1 <- R0"));
  assert!(text.contains("GETTABUP"));
  let mut source = Vec::new();
  reconstruct(&converted, &mut source)?;
  let source = String::from_utf8(source)?;
  assert!(source.contains("Reconstructed Lua 5.2"));
  assert!(source.contains("return print("));
  assert!(!source.contains("local _ENV"));
  assert!(deluac::vm::adapt_bytecode(&mlua::Lua::new(), EXAMPLE).is_err());
  Ok(())
}

#[test]
fn extended_operands_keep_their_payloads_and_reference_roles() -> Result<()> {
  let mut chunk = Chunk::decode(EXAMPLE)?;
  chunk.main.children.clear();
  chunk.main.constants = vec![Constant::String(b"extended\0".to_vec())];
  chunk.main.code = vec![
    11 | (1 << 23), // NEWTABLE R0
    2 | (1 << 6),
    39, // LOADKX R1, EXTRAARG K0
    36 | (1 << 23),
    39 | (1 << 6), // SETLIST R0 1, EXTRAARG batch 1
    31 | (2 << 23),
    31 | (1 << 23),
  ];
  let mut text = Vec::new();
  render_source(&chunk, &mut text, OptimizationLevel::Roundtrip)?;
  assert!(String::from_utf8(text)?.contains("\"extended\""));
  let mut shifted = Chunk::decode(&chunk.encode(chunk.layout)?)?;
  shifted.main.constants.insert(0, Constant::Nil);
  shifted.main.code[2] += 1 << 6;
  assert!(chunk.matches_after_resolving_references(&shifted));
  shifted.main.code[4] += 1 << 6;
  assert!(!chunk.matches_after_resolving_references(&shifted));
  Ok(())
}

#[test]
fn resolved_references_follow_reordered_upvalues_and_constants() -> Result<()> {
  let original = Chunk::decode(EXAMPLE)?;
  let mut other = Chunk::decode(EXAMPLE)?;
  let f = &mut other.main.children[0];
  f.bindings.as_mut().unwrap().swap(0, 1);
  f.constants.insert(0, Constant::Nil);
  f.code[0] += (1 << 23) + (1 << 14); // GETTABUP R1 U1 K1
  f.code[2] -= 1 << 23; // GETUPVAL R3 U0
  assert!(original.matches_after_resolving_references(&other));
  other.main.children[0].code[0] -= 1 << 23;
  assert!(!original.matches_after_resolving_references(&other));
  Ok(())
}

#[test]
fn rejects_incomplete_chunks_and_invalid_payloads() -> Result<()> {
  for end in 0..EXAMPLE.len() {
    assert!(Chunk::decode(&EXAMPLE[..end]).is_err());
  }
  for i in [4, 5, 12, 13, 14, 15, 16, 17] {
    let mut corrupt = EXAMPLE.to_vec();
    corrupt[i] = 0xff;
    assert!(Chunk::decode(&corrupt).is_err());
  }
  let mut chunk = Chunk::decode(EXAMPLE)?;
  for words in [
    vec![2],
    vec![2, 31],
    vec![36],
    vec![39],
    vec![37 | (5 << 14)],
    vec![34, 31],
    vec![35],
  ] {
    chunk.main.code = words;
    assert!(render_source(&chunk, &mut Vec::new(), OptimizationLevel::Roundtrip).is_err());
  }
  Ok(())
}

#[test]
fn capture_only_change_fails_both_comparisons() -> Result<()> {
  let original = Chunk::decode(EXAMPLE)?;
  let mut other = Chunk::decode(EXAMPLE)?;
  other.main.children[0].bindings.as_mut().unwrap()[1] = UpvalueBinding::Stack(1);
  assert!(!original.matches_after_resolving_references(&other));
  assert_ne!(
    original.encode(original.layout)?,
    other.encode(other.layout)?
  );
  let comparison = compare_ir(&original, &other, OptimizationLevel::Roundtrip);
  assert!(!comparison.indexed_match && !comparison.resolved_match);
  let mut text = Vec::new();
  write_verified_source(
    &original,
    b"return",
    Some(&other),
    "test",
    OptimizationLevel::Roundtrip,
    &mut text,
  )?;
  assert!(String::from_utf8(text)?.contains("Executable bytecode: different (first at main.0)"));
  Ok(())
}

#[test]
fn verification_requires_the_input_dialect() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let path = dir.path().join("example.luac");
  fs::write(&path, EXAMPLE)?;
  let command = || Command::new(env!("CARGO_BIN_EXE_deluac"));
  let result = command()
    .args(["--roundtrip", "--lua-version", "5.1.5"])
    .arg(&path)
    .output()?;
  assert!(!result.status.success());
  let row: serde_json::Value = serde_json::from_slice(&result.stdout)?;
  assert_eq!(row["status"], "error");
  assert!(row["error"].as_str().unwrap().contains("Lua 5.2 chunk"));
  let result = command()
    .env("PATH", dir.path())
    .arg("--source")
    .arg(&path)
    .output()?;
  assert!(result.status.success());
  assert!(String::from_utf8(result.stdout)?.contains("Verification skipped"));
  let result = command()
    .env("PATH", dir.path())
    .args(["--source", "--solve"])
    .arg(&path)
    .output()?;
  assert!(!result.status.success());
  assert!(String::from_utf8_lossy(&result.stderr).contains("luac5.2"));
  Ok(())
}

fn checked(command: &mut Command) -> Result<Vec<u8>> {
  let output = command.output()?;
  ensure!(
    output.status.success(),
    "{command:?} failed\n{}\n{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  Ok(output.stdout)
}

fn execute(program: &Path, file: &Path) -> Result<Vec<u8>> {
  checked(Command::new(program).arg(file))
}

#[test]
#[ignore = "requires stock luac5.2"]
fn compiler_release_selection_and_exported_names() -> Result<()> {
  let compiler = std::env::var_os("LUAC52").unwrap_or_else(|| "luac5.2".into());
  let dir = tempfile::tempdir()?;
  let input = dir.path().join("sample.luac");
  let export = dir.path().join("export");
  fs::write(&input, EXAMPLE)?;
  let command = |release: &str| {
    Command::new(env!("CARGO_BIN_EXE_deluac"))
      .args(["--roundtrip", "--lua-version", release, "--luac"])
      .arg(&compiler)
      .arg("--recompiled-dir")
      .arg(&export)
      .arg(&input)
      .output()
  };
  let bad = command("5.1.2")?;
  assert!(!bad.status.success());
  assert!(String::from_utf8_lossy(&bad.stderr).contains("expected Lua 5.1.2"));
  assert!(!export.exists());
  let ok = command("5.2.4")?;
  assert!(ok.status.success());
  let chunk = Chunk::decode(&fs::read(export.join("sample.luac"))?)?;
  assert_eq!(chunk.main.source, b"sample.luac\0");
  assert_eq!(chunk.main.children[0].source, chunk.main.source);
  Ok(())
}

#[test]
#[ignore = "requires stock Lua 5.2.4 and luac5.2"]
fn stock_compiler_and_vm_preserve_evaluation_order_and_scope() -> Result<()> {
  let compiler = std::env::var_os("LUAC52").unwrap_or_else(|| "luac5.2".into());
  let lua = std::env::var_os("LUA52").unwrap_or_else(|| "lua5.2".into());
  let lua = Path::new(&lua);
  let dir = tempfile::tempdir()?;
  let source = dir.path().join("example.lua");
  let input = dir.path().join("input.luac");
  let recovered = dir.path().join("recovered.lua");
  let command = || Command::new(env!("CARGO_BIN_EXE_deluac"));
  let cases = [
    (
      r#"local function zeros()
  return {0.0, -0.0, -0.0, 0.0}
end
local t = zeros()
assert(1 / t[1] > 0 and 1 / t[2] < 0 and 1 / t[3] < 0 and 1 / t[4] > 0)
print(1 / t[1], 1 / t[2])"#,
      true,
    ),
    (
      r#"local function choose(outer, first, second, emit)
  if outer then
    local spare = 0
    if first and second then
      emit(first)
      spare = second
      return function() return spare end
    end
  else
    emit(outer)
  end
end
print(choose(true, 2, 3, print)())
choose(false, 2, 3, print)
choose(true, false, 3, print)
choose(true, 2, false, print)"#,
      true,
    ),
    (
      r#"local function step(active)
  local i = 0
  while i < 4 do
    i = i + 1
    if (active and i == 1) or i == 3 then break end
    print(i)
  end
  return i
end
print(step(true), step(false))"#,
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/copied_results.lua"),
        r#"
local function read() return false, "unused" end
print(CopyThenCall(0, read, print), CompareThenCall(nil, 1, 2, print))
Adjust(7, 6, print)
AddOffset(10, -2, print)
print(Sum(8, read), Weight({}, 3, true), Combined({weight=2}, 3))
print(ReadLength({label="row"}))
print(Flag({active=read}))"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/tested_locals.lua"),
        r#"
local function read() return 5, 6 end
print(Classify(read))
Report({score=5}, {minimum=6}, print)
Collect({{size=2}, {size=0}, {size=3}}, function(x) print(x.size) end)
Continue({state={}, current="ok", count=2}, print)
local stream = {poll=read, read=read}
print(MakeReader(stream, {value=5})())
Dispatch(read, false, print)
Temporary(read, print)"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/explicit_choices.lua"),
        r#"
print(SetFlag(true), SetFlag(false, {left=1,right=2}))
print(TestFlag(false, error), TestFlag(true, function() return nil, 2 end))
print(table.concat(MakeList(true, "a", function() return "b", "c" end), ","))
print(MakeList(false, 0, error))
print(Options(0).count, Separate({first=false}, "fallback"))
print(Lookup({key="a"}, {a=false}, "missing"))
print(Wrapped({key="a"}, {}), CheckLimit(1, 3))"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/guarded_exits.lua"),
        r#"
local reads = 0
local function read()
  reads = reads + 1
  assert(reads <= 3)
  if reads == 1 then return "x" end
end
local function check(value)
  print(value)
  return reads == 3
end
print(Retry(check, read))
print(Drain(function() return nil, "lost" end))
print(Scan(" @@ x", 1))
print(Factory(false, "tag")(), Choose(true)("ok"))
print(Converted(nil, "x"), Separate(false, ""))
function Settings() return { key = "id" } end
function Read(key) return key end
function Finish(value) return value .. "!" end
print(Fetch(), Updated(Settings, Read, Finish))"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/guard_registers.lua"),
        r#"
local function record(key) print(key) return key end
local run = Reset("key", record)
print(run())
local callbacks = {}
local get = Observe({active=true, name="id"}, function(key, cb) callbacks[key] = cb end)
callbacks.open("a")
callbacks.close("b")
local log, marker = get()
print(table.concat(log, ","), marker)
local sink = {}
print(Transfer({"a","b"}, sink, 4))
print(sink[4], sink[5])
local calls = 0
print(Parse({next = function()
  calls = calls + 1
  return calls < 3
end}))
print(Parse({next = function() return true, "stop" end}))
print(Format({size=2, final=true}, "n"), Format({}, "n"))
local read
local function watch(f) read = f end
local current = Keep({active=true}, watch)
print(read() == current, current())
print(Keep({active=false}, watch), read())"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/reused_temporaries.lua"),
        r#"
local rows = {{name = "a"}, {name = "b"}}
print(Names(rows), Names({}))
print(Mask({child = {next = {enabled = true}}, data = {name = "key", title = "label"}}))
print(Message({id = 1, extra = 3}))
local cache = {data = {}}
function cache:fill(key) self.data[key] = 3 end
print(Update(cache, 1), Update(cache, 1))
local out = {}
Box({list = rows}, out)
local input = {get = function() return {first = 4, second = 7} end}
function input:accept(k) return k + 1 end
print(out.read(2).name, Pick({}, input))
state = {output = {}}
Publish(rows)
print(table.concat(state.output.current, ","))"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/scope_exits.lua"),
        r#"
function ready() return true end
print(Scan({live = true}, function() print("take") return true end))
function observe(k) print(k) end
local seen, ordered, watch = Collect(function() return {1, 2} end)()
print(seen ~= ordered, type(watch()))
print(MapValues(print, true)())
function clear() print(value) end
function publish(old) print(old) end
value, source = 2, 4
print(Reset(true))
current, other = "left", "right"
Exchange(true)
print(current, other)
hooks = {}
function valid() return false end
Make(function(k) return k == false end)
print(hooks.read(), hooks.id())
local saved
local read = Rebind(function() return 5 end, function(n, step) saved = step end)
print(saved(8), read())
"#
      ),
      true,
    ),
    (
      r#"
function put()
  do local x = false flag = x end
  print(flag)
  do local y = nil flag = y end
  print(flag)
  flag = nil
  print(flag)
  do local z = 42 flag = z end
  print(flag)
end
put()
"#,
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/captured_methods.lua"),
        r#"
local src, dst = {}, {}
function src:read(n) print("read", n) return n * 2, "discard" end
function src:limit() return 6 end
local out = Gather(src, 3)
print(out[1](), out[2](), out[3]())
Save(src, dst)
print(dst.first(), dst.second())
print(Register(src, false, error))
"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/shared_paths.lua"),
        r#"
local entry = setmetatable({}, {__index = function(_, key) print(key) end})
print(Accept(nil, 1, print), Accept(entry, 1, print))
Route(false, nil, print)
Route(entry, {tag = "any"}, print)
Dispatch(function(k) print(k) return k ~= "north" end, print)
Dispatch(function(k) print(k) return true end, print)
Separate(true, false, print)
Separate(false, true, print)
"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/short_circuit_fallbacks.lua"),
        r#"
local row = setmetatable({}, {__index = function(_, key) print(key) end})
local function read(...) print("read", select('#', ...)) return false, "extra" end
local function backup() print("backup") return "other", "extra" end
for _, flag in ipairs({false, true}) do
  for _, choose in ipairs({SelectValue, UpdateValue, SeparateValue, SelectBoth, SelectEither}) do
    local function report(...)
      local value, same = ...
      print(select('#', ...), value, same == row)
    end
    report(choose(flag, row, read, backup))
  end
end"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/loop_entries.lua"),
        r#"
print(Aligned(nil, 42))
print(Aligned({1, 3}, {1, 2, 3}))
print(Pump({}, function(i) print("stop", i) return i == 2 end,
  function(i) print("keep", i) return true end))
print(Consume({active = false, count = 1}, error))
print(Prefix({{rank = 2}, {rank = 5}}, 3))
"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/closure_receivers.lua"),
        r#"
local pane, target = {}, {}
local function make() return pane end
function target:load() print(pane.poll(), self.activate()) end
Attach(target, make)
AttachCaptured(target, make, 8)
AttachDirect(target, make)
"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/loop_bindings.lua"),
        r#"
print(FindValue("abc 123", {"x", "(%d+)"}))
print(FindValue("abc 123", {"%a+", "x"}))
local items = {7, 4}
local function take() return table.remove(items) end
print(Drain(take, 3), Drain(take, 5))
local read
Replace(1, 11)
Release(1, function(callback) read = callback end)
Release(1, error)
Replace(1, 12)
arg = {"command"}
print(read(), Commands())
Schedule(false, error, 1)
Schedule(true, function(callback)
  print(callback())
  read = callback
end, 13)
print(read())"#
      ),
      true,
    ),
    (
      r#"function Collect(items, visit)
  local result
  do
    local rows = {}
    local index = 1
    for _, item in ipairs(items) do
      rows[index] = visit(item)
      index = index + 1
    end
    result = rows
  end
  return visit(result)
end
print(Collect({3, 7}, function(item)
  if type(item) == "table" then return table.concat(item, ",") end
  return item + 1
end))"#,
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/lexical_frames.lua"),
        r#"
local callbacks = History({3, 5, 7}, false)
print(callbacks[1](), callbacks[2](), callbacks[3]())
print(#History({8, 9}, true))
local out = setmetatable({}, {__newindex = function(t, k, v)
  print(k, v)
  rawset(t, k, v)
end})
local function pair() return 11, 12 end
print(WritePair(out, pair), WriteOnce(out, pair))
local iter, rows, start = ipairs({4, 5})
print(Scan(iter, print, rows, start, 99))
print(Build({key = 13}).out[1][1])"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/parallel_results.lua"),
        r#"
local row = {key = "left", first = 4, saved = 6, fallback = 2, replacement = 8}
local out = setmetatable({}, {__newindex = function(_, k, v) print(k, v) end})
Extra(out, row)
Padded(out, row)
print(select(3, Tail(out, row, false, 5)))
print(select(2, Copies(out, row)))"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/branch_closures.lua"),
        include_str!("roundtrip/branch_closures_checks.lua"),
        "\nprint(trace)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/guard_calls.lua"),
        include_str!("roundtrip/guard_calls_checks.lua"),
        "\nprint(calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/shared_operands.lua"),
        include_str!("roundtrip/shared_operands_checks.lua"),
        "\nprint(calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/loop_lifetimes.lua"),
        include_str!("roundtrip/loop_lifetimes_checks.lua"),
        "\nprint(sum)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/branch_tables.lua"),
        include_str!("roundtrip/branch_tables_checks.lua"),
        "\nprint(#calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/branch_captures.lua"),
        include_str!("roundtrip/branch_captures_checks.lua"),
        "\nprint(result)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/bound_values.lua"),
        include_str!("roundtrip/bound_values_checks.lua"),
        "\nprint(row.tag)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/threaded_branch_closes.lua"),
        include_str!("roundtrip/threaded_branch_closes_checks.lua"),
        "\nprint(value)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/captured_initializers.lua"),
        include_str!("roundtrip/captured_initializers_checks.lua"),
        "\nprint(#log)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/local_assignment_copies.lua"),
        include_str!("roundtrip/local_assignment_copies_checks.lua"),
        "\nprint(total)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/captured_operands.lua"),
        include_str!("roundtrip/captured_operands_checks.lua"),
        "\nprint(out[3])"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/closure_arm_exits.lua"),
        include_str!("roundtrip/closure_arm_exits_checks.lua"),
        "\nprint(#callbacks)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/branch_local_lifetimes.lua"),
        include_str!("roundtrip/branch_local_lifetimes_checks.lua"),
        "\nprint(reason)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/single_pass_loops.lua"),
        include_str!("roundtrip/single_pass_loops_checks.lua"),
        "\nprint(text)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/comparison_bindings.lua"),
        include_str!("roundtrip/comparison_bindings_checks.lua"),
        "\nprint(steps)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/record_assignment_order.lua"),
        include_str!("roundtrip/record_assignment_order_checks.lua"),
        "\nprint(record.count)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/short_circuit_literals.lua"),
        include_str!("roundtrip/short_circuit_literals_checks.lua"),
        "\nprint(state.record.count)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/arithmetic_operand_slots.lua"),
        include_str!("roundtrip/arithmetic_operand_slots_checks.lua"),
        "\nprint(out.pos)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/short_circuit_call_arguments.lua"),
        include_str!("roundtrip/short_circuit_call_arguments_checks.lua"),
        "\nprint(calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/branch_result_groups.lua"),
        include_str!("roundtrip/branch_result_groups_checks.lua"),
        "\nprint(root.data)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/choice_field_tests.lua"),
        include_str!("roundtrip/choice_field_tests_checks.lua"),
        "\nprint(b)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/assignment_frames.lua"),
        include_str!("roundtrip/assignment_frames_checks.lua"),
        "\nprint(#history)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/loop_scopes.lua"),
        include_str!("roundtrip/loop_scopes_checks.lua"),
        "\nprint(calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/guard_operands.lua"),
        include_str!("roundtrip/guard_operands_checks.lua"),
        "\nprint(visits)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/ordered_store_frames.lua"),
        include_str!("roundtrip/ordered_store_frames_checks.lua"),
        "\nprint(computed)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/nested_list_values.lua"),
        include_str!("roundtrip/nested_list_values_checks.lua"),
        "\nprint(node.value)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/nested_call_frames.lua"),
        include_str!("roundtrip/nested_call_frames_checks.lua"),
        "\nprint(out.result)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/guard_bindings.lua"),
        include_str!("roundtrip/guard_bindings_checks.lua"),
        "\nprint(seen)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/threaded_branches.lua"),
        include_str!("roundtrip/threaded_branches_checks.lua"),
        "\nprint(out.item)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/branch_slots.lua"),
        include_str!("roundtrip/branch_slots_checks.lua"),
        "\nprint(w)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/result_slots.lua"),
        include_str!("roundtrip/result_slots_checks.lua"),
        "\nprint(out.first)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/upvalue_fields.lua"),
        include_str!("roundtrip/upvalue_fields_checks.lua"),
        "\nprint(out.size)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/captured_bindings.lua"),
        include_str!("roundtrip/captured_bindings_checks.lua"),
        "\nprint(out.sum(5))"
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/explicit_writes.lua"),
        r#"
local function check(x) return x ~= nil, x or "row" end
print(Validate(nil, check))
print(Validate({reason = "invalid"}, check))
print(Validate({valid = true, name = "blue"}, check))
print(MaybeName(nil), MaybeName({name = "red"}))
print(Sum(nil))
print(Sum(function() return nil, "empty" end))
print(CopyCount({9, 8, 7}))
local function pair(x) return x, x * 2 end
local result = CopyMapped({x = 5, y = 6}, {}, pair)
print(result.x, result.y, KeepFirst("first", "second"))
local items = {4, 5, 6}
print(Sum(function() return table.remove(items) end))"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/captured_calls.lua"),
        r#"
local data = {value = 4, values = {3}}
local describe = Factory(function(_, t) return t end, data)
data.value = 6
print(describe())
local function invoke(f) return f() end
print(Dispatch(function() return data end, invoke))
print(Forward(function() return false end, invoke)())
local rows = {{name = "A"}, {}, {name = "C", last = true}, {name = "D"}}
local function select_row(label) return label ~= nil, label end
local function read(row) return row.name end
local function note(row) return row.name:lower() end
local list = CollectRows(rows, select_row, read, note)
local index = IndexRows(rows, select_row, read, note)
print(list.D, list.C(), list.A())
print(index.A(), index.D())
local saved = {}
function probe(f) saved[#saved + 1] = f return f() == "a" end
print(FilterRows(rows, select_row, read, note).name)
print(saved[1](), saved[2]())"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/local_groups.lua"),
        r#"
print(FormatRow({name = "a", x = 2, y = 3}))
print(Collapse("one     two"), Arguments(function(...) return select('#', ...) end, 4))
local cells = Snapshots({"1:red:x", "", "2:green:y", "invalid"})
print(cells.green[1], cells.green[2](), cells.red[2]())"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/closing_branches.lua"),
        r#"
print(Resolve({value = 7}).read(), Nest(6)(), Recurse(2)(4))
print(Switch({value = 4, offset = -2}).read(), Switch({}).read)
local obj = Build(7)
print(obj() == 9, obj.read() == obj, Alias(5).get())
local rows = {
  {name = "a", value = 5, active = true, extra = 6, ready = true, key = 8, choice = 1},
  {name = "b", value = 9, last = true},
  {name = "c", value = 4, active = true, extra = 3, ready = true, key = 6, choice = 2},
}
local labels, routes, picks = Labels(rows), Routes(rows), Select(rows)
local row, n, inc = routes[1]()
print(row == rows[1], n, inc, routes[2], routes[3]() == rows[3])
print(labels[2][3], labels[3][2](), labels[1][2]())
print(picks[2], picks[3](), picks[1]())"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/closure_frames.lua"),
        r#"
local box = Export({}).value
local callbacks = Capture({x = 2, y = 3})
print(Snapshot(1).value(), box.load() == box, box().box == box)
print(callbacks.more(), callbacks.read())
print(table.concat(Numbers(-4).numbers, ","))"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("corpus/fixtures/forward_closures.lua"),
        r#"
local read, value = Readers(4)
print(Select(value, true), Select(value, false), read(10))
print(Open(3)())
local sum, n = Recursive()
print(sum(n))"#
      ),
      true,
    ),
    (
      r#"function Read(row)
  local a, b
  do
    local t = make(row)
    a, b = t.a, t.b
  end
  local c, d
  do
    local t = make(row)
    c, d = t.c, t.d
  end
  return a, b, c, d
end
make = function(row) return row end
print(Read({a = 1, b = 2, c = 3, d = 4}))"#,
      true,
    ),
    (
      r#"function Read(row)
  local read, write
  local value = row.base
  read = function() return value end
  write = function(x) value = x end
  return read()
end
print(Read({base = 7}))"#,
      true,
    ),
    (
      r#"local count = 0
for _, value in ipairs({{}, {stop = true}, false}) do
  if not value or value.stop then break end
  count = count + 1
end
print(count)"#,
      true,
    ),
    (
      r#"function Read(row, ...)
  local first, second, third = row.value
  local a, b = ...
  return function() return a, b, third end
end
print(Read({value = 1}, 3, 4)())"#,
      true,
    ),
    (
      r#"function Read(row)
  do
    local v = row.input
    row.output = v
  end
  return row.output
end
print(Read({input = 4}))"#,
      true,
    ),
    (
      r#"local emit = print
local f
f = function(v) return emit(v) end
f(42)"#,
      true,
    ),
    (
      r#"local m = {}
do
  local emit = print
  local f
  f = function() return emit() end
  function m.run() return f() end
end
return m"#,
      true,
    ),
    (
      r#"local callbacks = {}
for i, v in ipairs({2, 4, 6}) do
  local x = v + 1
  callbacks[i] = function() return v + x end
end
print(callbacks[1](), callbacks[2](), callbacks[3]())"#,
      true,
    ),
    (
      r#"local callbacks = {}
for i = 1, 3 do
  local x = i * 2
  callbacks[i] = function() return i + x end
end
print(callbacks[1](), callbacks[2](), callbacks[3]())"#,
      true,
    ),
    (
      r#"local callbacks = {}
for i, v in ipairs({1, 2, 3}) do
  local x = v * 2
  callbacks[i] = function() return v * x end
  if v == 2 then break end
end
print(callbacks[1](), callbacks[2]())"#,
      true,
    ),
    (
      r#"local callbacks = {}
for i = 1, 3 do
  local x = i * 2
  if i == 2 then
    callbacks[i] = function() return i + x end
  else
    callbacks[i] = function() return x end
  end
end
print(callbacks[1](), callbacks[2](), callbacks[3]())"#,
      true,
    ),
    (
      r#"local n = ...
return function(x)
  return print(x, n)
end"#,
      true,
    ),
    (
      r#"local t = { k = "old" }
local function replace()
  t = { k = "new" }
  return "k"
end
local function snapshot() return (t)[replace()] end
local function live() return t[replace()] end
print(snapshot())
t = { k = "old" }
print(live())"#,
      true,
    ),
    (
      r#"local o = { ["goto"] = function(self) return self.k end, k = "ok" }
print(o["goto"](o))
local function counter()
  local _ENV = { n = 12 }
  return function() n = n + 1 return n end
end
local count = counter()
print(count(), count())"#,
      false,
    ),
    (
      r#"local callbacks = {}
for _, x in ipairs({1,2,3,4}) do
  local n = x
  callbacks[x] = function() return n end
  if x == 3 then break end
end
print(callbacks[1](),callbacks[2](),callbacks[3]())"#,
      false,
    ),
    (
      r#"local n = 0
::again::
n = n + 1
if n < 3 then goto again end
print(n)"#,
      false,
    ),
  ];
  for (code, exact) in cases {
    fs::write(&source, code)?;
    for stripped in [false, true] {
      let mut compile = Command::new(&compiler);
      if stripped {
        compile.arg("-s");
      }
      checked(compile.arg("-o").arg(&input).arg(&source))?;
      let expected = execute(lua, &input)?;
      let mut roundtrip = command();
      roundtrip
        .args(["--roundtrip", "--lua-version", "5.2.4", "--luac"])
        .arg(&compiler)
        .arg("--solve");
      if exact {
        roundtrip.arg("--require-identical");
      }
      let row: serde_json::Value = serde_json::from_slice(&checked(roundtrip.arg(&input))?)?;
      assert_eq!(row["binary_identical"], true);
      assert_eq!(row["lua_version"], "5.2");
      for opt in ["-O0", "-O3"] {
        let bytes = checked(
          command()
            .args(["--source", opt, "--luac"])
            .arg(&compiler)
            .arg(&input),
        )?;
        if exact && opt == "-O0" {
          let text = String::from_utf8_lossy(&bytes);
          assert!(text.contains("-- Executable bytecode: identical"), "{text}");
        }
        fs::write(&recovered, &bytes)?;
        assert_eq!(
          execute(lua, &recovered)?,
          expected,
          "{}",
          String::from_utf8_lossy(&bytes)
        );
      }
    }
  }
  Ok(())
}
