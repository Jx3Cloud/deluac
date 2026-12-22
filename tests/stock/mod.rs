//! Exercise the shared language subset against each stock compiler and VM.
mod headers;
mod iterator_guards;
mod loop_headers;
mod loop_transfers;
mod readable;
mod reuse;

use anyhow::{ensure, Context, Result};
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn checked(command: &mut Command) -> Result<Vec<u8>> {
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

// Moving a capture or the label by one slot can change which values
// the next iterator call can overwrite. The goto may carry its own
// close, share a close with fallthrough, or bypass the binding's close.
fn iteration_capture_cases() -> Vec<String> {
  let mut cases = Vec::new();
  for guard in ["if v < 3 then", "local check = v < 3\n  if check then"] {
    for tail in ["", "local x = -1", "local x, y = -1, -2"] {
      for transfer in ["if n then goto step end", "goto step"] {
        cases.push(format!(
          r#"local f = {{}}
for i, v in ipairs({{1, 2, 3}}) do
  {guard}
    local n = v
    f[i] = function() return n end
    {transfer}
  end
  {tail}
  ::step::
end
print(f[1](), f[2]())"#
        ));
      }
    }
  }
  // A single transfer can close one captured slot and leave another
  // open. Include a numeric loop, where the latch is a single word.
  for tail in ["", "local x = -1", "local x, y = -1, -2"] {
    cases.push(format!(
      r#"local f = {{}}
for i = 1, 3 do
  if i < 3 then
    local m, n = i, i + 10
    f[i] = function() return m, n end
    if n then f.last = i goto step end
  end
  {tail}
  ::step::
end
print(f[1](), f[2]())"#
    ));
  }
  // Both the loop variable and the arm's local escape through a
  // closure. The iterator has its own close after the terminal label.
  cases.push(
    r#"local f = {}
for i, v in ipairs({3, 5, 7}) do
  if i < 3 then
    local n = v
    f[i] = function() return n, i end
    goto step
  end
  ::step::
end
print(f[1](), f[2]())"#
      .into(),
  );
  // The same closing jumps can end three real lexical scopes when a
  // captured binding was already initialized outside the guarded arm.
  cases.push(
    r#"local f = {}
for i, v in ipairs({3, 5, 7}) do
  local k = v + 1
  if i < 3 then
    f.seen = true
    local n = v - 1
    f[i] = function() return i, n, k end
  end
end
print(f[1](), f[2]())"#
      .into(),
  );
  // The first goto leaves a nested block and skips the jump over
  // the else arm. Later calls can reuse both captured slots.
  for header in ["for i = 1, 4 do", "for _, i in ipairs({1, 2, 3, 4}) do"] {
    cases.push(format!(
      r#"local saved = {{}}
local function save(f) saved[#saved + 1] = f end
local function walk(save, stop)
  {header}
    local x = i
    save(function() return x end)
    if i == 1 then
      do
        local h = 1
        save(function() return h, i end)
      end
      goto step
    else
      print(i)
    end
    if i == 3 then
      do
        local h = 3
        save(function() return h, i end)
      end
      goto step
    end
    if stop then return 7 end
    ::step::
  end
  return 8
end
print(walk(save, false))
print(walk(save, true))
for _, f in ipairs(saved) do print(f()) end"#
    ));
  }
  // Two closures capture different bindings allocated to the same slot.
  cases.push(
    r#"local f = {}
for i, v in ipairs({1, 2, 3}) do
  if v < 3 then
    local n = v
    f[i] = function() return n end
    goto step
  end
  local q = i + 6
  f.last = function() return q end
  ::step::
end
print(f[1](), f[2](), f.last())"#
      .into(),
  );
  // The test can skip a store, a break, or an entire declaration.
  // Some labels end an inner block with more code in the same loop.
  let each = "for i, v in ipairs({1, 2, 3}) do";
  let nested = "for i, v in ipairs({1, 2, 3}) do\n  do";
  // A read after the label keeps x in the loop's enclosing block.
  let live = "for i, v in ipairs({1, 2, 3}) do\n  local x = v + 4\n  do";
  let pretest = "local i = 0\nwhile i < 3 do\n  i = i + 1";
  let posttest = "local i = 0\nrepeat\n  i = i + 1\n  do";
  let guard = "if i < 3 then";
  let flag = "local ok = i < 3\n    if ok then";
  let transfer = "if n then goto step end";
  let store = "if i == 2 then goto step end\n      f.missed = i";
  let stop = "if n then goto step end\n      break";
  let next = "local x = -1\n    ::step::";
  let pair = "local x, y = -1, -2\n    ::step::";
  let follow = "end\n  f.last = v\nend";
  let check = "end\n  if i == 3 then break end\nend";
  for (start, block, captured, jump, tail, finish) in [
    (each, flag, "v", store, next, "end"),
    (each, flag, "v", transfer, "::step::", "f.last = v\nend"),
    (nested, guard, "v", stop, pair, check),
    (nested, "do", "v", store, next, follow),
    (live, guard, "v", store, next, "end\n  f.last = x\nend"),
    (pretest, guard, "i", transfer, next, "end"),
    (pretest, guard, "i", stop, next, "end"),
    (pretest, guard, "i", stop, "::step::", "end"),
    (posttest, guard, "i", store, next, "end\nuntil i == 3"),
  ] {
    // A Lua 5.4 closure may see the print function in the reused
    // slot. Compare numeric values without printing VM addresses.
    cases.push(format!(
      r#"local f = {{}}
{start}
    {block}
      local n = {captured}
      f[i] = function() return n end
      {jump}
    end
    {tail}
  {finish}
print(tonumber(f[1]()), tonumber(f[2]()), f.missed, f.last)"#
    ));
  }
  // The first two iterations jump over the break. The last one
  // closes both bindings before the store after the label can run.
  cases.push(
    r#"local f = {}
local i = 0
repeat
  i = i + 1
  local a = i + 4
  f.old = function() return a end
  do
    do
      local n = i
      f[i] = function() return n end
      if i < 3 then goto step end
      break
    end
    local t = -1
    ::step::
  end
  f.last = a
until i == 3
print(f[1](), f[2](), f[3](), f.old(), f.last)"#
      .into(),
  );
  // The second capture shares a slot with the next numeric loop.
  // Each arm jumps to the same label after its own work.
  cases.push(
    r#"local function run(save, emit, skip)
  local i = 0
  while i < 4 do
    i = i + 1
    local first = i
    save(function() return first end)
    if i == 1 then
      local second = i + 1
      save(function() return second end)
      second = second + 1
      goto step
    end
    if i == 2 then
      for j = 1, 2 do
        if skip then goto step end
        emit(j)
      end
      goto step
    end
    emit(9)
    ::step::
  end
end
local saved = {}
local function save(f) saved[#saved + 1] = f end
run(save, print, false)
run(save, print, true)
for _, get in ipairs(saved) do print(get()) end"#
      .into(),
  );
  // An ordinary then arm can also jump over a closing break. There
  // is no goto here and each closure must keep its own iteration.
  for start in [each, pretest] {
    cases.push(format!(
      r#"local f = {{}}
{start}
  local n = i
  f[i] = function() return n end
  if i == 1 then f.hit = i else break end
end
print(f[1](), f[2](), f.hit)"#
    ));
  }
  // Each arm creates a fresh capture in the same register. The
  // closing jump at the end of the then arm skips the else.
  cases.push(
    r#"local f = {}
for i = 1, 3 do
  if i == 1 then
    local n = i
    f[i] = function() return n end
  else
    local m = -i
    f[i] = function() return m end
  end
end
print(f[1](), f[2](), f[3]())"#
      .into(),
  );
  cases
}

pub fn check(release: &str, extra: &[(&str, bool)]) -> Result<()> {
  let (version, _) = release
    .rsplit_once('.')
    .context("expected Lua patch release")?;
  let suffix = version.replace('.', "");
  let compiler =
    std::env::var_os(format!("LUAC{suffix}")).unwrap_or_else(|| format!("luac{version}").into());
  let lua =
    std::env::var_os(format!("LUA{suffix}")).unwrap_or_else(|| format!("lua{version}").into());
  let lua = Path::new(&lua);
  let dir = tempfile::tempdir()?;
  let source = dir.path().join("example.lua");
  let input = dir.path().join("input.luac");
  let recovered = dir.path().join("recovered.lua");
  let command = || Command::new(env!("CARGO_BIN_EXE_deluac"));
  headers::check(dir.path(), &compiler, lua)?;

  // Select a child that inherits _ENV after another capture, including on
  // stripped inputs where the environment can only be found via descriptors.
  fs::write(
    &source,
    "local base = 40\nreturn function(x) return base + math.abs(x) end",
  )?;
  checked(Command::new(&compiler).arg("-o").arg(&input).arg(&source))?;
  let mut stripped = deluac_core::Chunk::decode(&fs::read(&input)?)?;
  let expected_env = stripped.prototypes().nth(1).unwrap().environment;
  assert_eq!(expected_env, Some(1));
  stripped.strip_debug();
  checked(
    Command::new(&compiler)
      .args(["-s", "-o"])
      .arg(&input)
      .arg(&source),
  )?;
  assert_eq!(stripped.encode(stripped.layout)?, fs::read(&input)?);
  for strip in ["true", "false"] {
    let fragment = checked(
      command()
        .args(["--lua-version", release, "-D", version, "--luac"])
        .arg(&compiler)
        .args(["--proto", "1", "--comment", "none", "--strip", strip, "-s"])
        .arg(&source),
    )?;
    let expr = std::str::from_utf8(&fragment)?;
    assert!(expr.contains("math.abs("), "{expr}");
    let context = if strip == "true" { "upvalue1" } else { "base" };
    fs::write(
      &recovered,
      format!("local {context} = 40\nlocal f = {expr}\nprint(f(-2))"),
    )?;
    assert_eq!(execute(lua, &recovered)?, b"42\n");
  }

  let cases = [
    // A jump from a repeat can be threaded back to the header of
    // the enclosing while. Each repeat still creates its own binding.
    (
      r#"local saved = {}
local function save(f) saved[#saved + 1] = f end
local function probe(_, v) return v end
local function visit(a, b, c, probe, emit, save, obj)
  local i = 0
  while i < 3 do
    i = i + 1
    if a then
      emit(i)
      goto step
    elseif c then
      emit(b)
      goto step
    end
    local j = 0
    repeat
      j = j + 1
      local y = probe(2, j)
      save(function() return y end)
      if j == 1 and obj.x then
        emit(j)
        goto step
      end
      if c then break end
    until probe(3, j) == 2
    emit(i)
    ::step::
  end
end
visit(false, 2, false, probe, print, save, {})
visit(false, 2, false, probe, print, save, {x = true})
for _, f in ipairs(saved) do print(f()) end"#,
      false,
    ),
    // The first call result is a guard. The second reuses its register
    // for a captured local which the first jump never initializes.
    (
      r#"local function visit(probe, emit, save, skip)
  local i = 2
  do
    if probe(1, skip) then
      save(function() return i end)
      goto step
    end
    local x = probe(1, i)
    save(function() return x end)
    local j = 0
    while j < 2 do
      j = j + 1
      local y = probe(2, j)
      save(function() return y end)
      if j == i then goto step end
      emit(j)
    end
    emit(i)
    ::step::
  end
  emit(9)
end
local saved = {}
local function save(f) saved[#saved + 1] = f end
local function probe(_, v) return v end
visit(probe, print, save, false)
visit(probe, print, save, true)
for _, f in ipairs(saved) do print(f()) end"#,
      false,
    ),
    // The literal arms produce shared tails. A label at their join
    // cannot skip the declaration that supplies the joined result.
    (
      r#"local function choose(a, b, c, probe)
  local x = (not (probe(b) or false) or c)
    and (probe(c) and false or true)
    or (not not probe(a) or b)
  return x
end

local function assign(a, b, c, probe)
  local x
  if (not ((nil and false) or (not c or b)) or (a or true) and c and probe(a)) or false then
    x = a
  else
    x = probe(b) and a == false
  end
  return x
end

local function probe(v)
  print("probe", v)
  return v
end

for _, a in ipairs({false, true, 0}) do
  for _, b in ipairs({false, true}) do
    for _, c in ipairs({false, true}) do
      print(choose(a, b, c, probe), assign(a, b, c, probe))
    end
  end
end"#,
      false,
    ),
    // The first arm captures its own local. Only the other arm
    // captures the enclosing loop body's binding.
    (
      r#"local function collect(skip, both, save)
  for i = 1, 3 do
    local item = {id = i}
    if skip then goto next end
    if i == 1 or both then
      local id = item.id
      save(function() return id end)
    else
      save(function() return item.id end)
    end
    ::next::
  end
end
local list = {}
collect(false, false, function(read) list[#list + 1] = read end)
print(list[1](), list[2](), list[3]())"#,
      true,
    ),
    // A jump inside the inner scope must close the enclosing item
    // before the next iteration overwrites its slot.
    (
      r#"local function collect(skip, both, save)
  for i = 1, 3 do
    local item = {id = i}
    if skip then goto next end
    if i == 1 or both then
      local id = i
      save(function() return id, item.id end)
      if both then goto next end
    else
      print(i)
    end
    ::next::
  end
end
local list = {}
collect(false, false, function(read) list[#list + 1] = read end)
print(list[1]())"#,
      true,
    ),
    // Stripping removes the current instruction's line, but both
    // endpoints of the function's source range survive.
    (
      r#"local function observe(expect)
  local where = debug.getinfo(2, "Sl")
  assert((where.linedefined == where.lastlinedefined) == expect)
  if where.currentline > 0 then
    assert((where.currentline == where.linedefined) == expect)
  end
end
local function here() observe(true) end
local function next_line()
  observe(false)
end
here()
next_line()"#,
      true,
    ),
    // Skipping the exit still leaves separate lexical closes for
    // the visible iteration variable and the body-local capture.
    (
      r#"local data = {9}
local f
for i = 1,#data do
  local x = data[i]
  f = function() return i,x end
  break
end
print(f())"#,
      true,
    ),
    (
      r#"local function save(n)
  local saved
  while true do
    local current = n
    saved = function() return current end
    if n == 1 then do break end
    elseif n == 0 then return "empty"
    else n = n - 1 end
  end
  return saved()
end
print(save(0), save(3))"#,
      true,
    ),
    (
      r#"local result = 0
for i = 1, 4 do
  if i == 1 then
    result = 1
  elseif i == 2 then
    goto use
    error("miss")
    ::use::
    result = result * 2
  else
    result = result + 4
  end
end
print(result)"#,
      true,
    ),
    // Labels are needed in the second loop. They must not replace
    // the first loop's two closing paths with a backward goto.
    (
      r#"local values={}
local i=1
repeat
  local j=i
  values[i]=function() i=j+1 return j end
until i == 4 or values[i]() ~= j
print(i,values[2]())
local t = {}
for i=1,3 do
  local temp
  goto init
  ::save:: t[i] = temp
  goto done
  print("unused")
  ::init::
  local x = i
  temp = function() return x end
  goto save
  print("skip")
  ::done::
end
print(t[1](),t[3]())"#,
      true,
    ),
    (
      r#"local seen = ""
local function log(x)
  seen = seen .. x
  return x, -x
end
a,b = log(4), 6, log(3), log(8)
print(seen .. a .. b)"#,
      true,
    ),
    (
      r#"local t = {}
local calls = 0
local function note(x) calls = calls + 1 return x end
t.x, t.y, saved = {1,2}, note(3), 6, note(4), false
print(t.x[2] + t.y + saved + calls)"#,
      true,
    ),
    (
      r#"local function call() error("never") end
assert(not (nil and call()))
assert(not not (73 or false))
assert((not not (nil and 42)) == false)"#,
      true,
    ),
    (
      r#"local function trial(test, event)
  repeat
    local n = 5
    if test then event(n) else break end
    event(2)
  until true
  event(3)
end
out = ""
local function emit(x) out = out .. x end
trial(true, emit)
trial(false, emit)
print(out)"#,
      true,
    ),
    (
      r#"local save = {}
do
  local out = {}
  local lib = math
  for i = 1, 2 do
    out[i] = function(x) return lib.abs(x) end
  end
  local a, b = out[1](-5), out[2](-7)
  local function get() return b end
  save[1], save[2] = a, get
end
result = save[1] + save[2]()
print(result)"#,
      true,
    ),
    (
      r#"local keep = {}
do
  local t = {}
  keep[1] = function() return t end
  local a, b, c = print, math.abs, string.len
  local function show() return a end
  local d = 7
  keep[2] = function() return show(), d end
end
local x = {}
print(#keep[1](), keep[2]() == print, #x)"#,
      true,
    ),
    (
      r#"local test = 5
do
  local function bad() error("test") end
  local ok, reason = pcall(bad)
  assert(not ok and reason)
end
local x = math.pi
while x > test do x = x - 1 end
print(x)"#,
      true,
    ),
    (
      r#"local function valid(i, a, b, last)
  print(i, a, b)
  return last
end
if valid(1) or valid(2, nil, nil, true) then print("accepted") end
print(not (valid(3, nil, nil, true) and nil))"#,
      true,
    ),
    (
      r#"local saved
do
  local words = {"one"}
  for j = 2, 4 do words[j] = j end
  words = table.concat(words, "/")
  saved = function() return words end
end
print(saved())"#,
      true,
    ),
    // Keep the unused slots above an operand and release a saved
    // table key before the next parallel assignment.
    (
      r#"local function update()
  local acc, next, scale
  acc = next * 3
  scale[acc] = next
end
local function rotate(t, key, a, b)
  t[a], a = b, key
  a, b = key, a
  return
end
local t = {}
rotate(t, 3, 7, 1)
print(t[7])"#,
      true,
    ),
    // A jump enters the second of two blocks. Its back edge must
    // reach the skipped block, including when it closes a capture.
    (
      r#"local out = {}
for i = 1, 3 do
  local f
  goto make
  ::save:: out[i] = f
  goto done
  error("unused")
  ::make::
  local v = i * 4
  f = function () return v end
  goto save
  error("unreachable")
  ::done::
end
print(out[1](), out[2](), out[3]())"#,
      true,
    ),
    (
      r#"local value = 3
goto first
::second:: value = value + 4
goto finish
::first:: value = value * 2
goto second
::finish:: print(value)"#,
      true,
    ),
    (
      r#"local value = 3
goto multiply
::plus:: value = value + 4
goto more
::multiply:: value = value * 2
goto plus
::last:: value = value - 1
goto finish
::more:: value = value * 5
goto last
::finish:: print(value)"#,
      true,
    ),
    // An assignment can reset a loop result before the first capture.
    (
      r#"local sum = 0
do
  local function plus(n) return n + 1 end
  local v
  for i = 1, 3 do v = plus(i) end
  sum = v
  v = nil
  local function check() return v, plus(sum) end
  print(check())
end
print(sum)"#,
      true,
    ),
    (
      r#"local result = 0
do
  local function step(x) return x + 2 end
  local v
  for _, item in ipairs({3, 5}) do v = step(item) break end
  result = v
  v = nil
  local function test() return v == nil and step(result) end
  print(test())
end
print(result)"#,
      true,
    ),
    // A closure argument and a result of the same call are captured
    // at different instructions. Both belong to the enclosing block.
    (
      r#"local function make(f) return 2, f end
do
  local amount = 0
  local count, update = make(function() amount = amount + 1 end)
  print(count)
  count = 7
  local function apply() update() end
  apply()
  print(count, amount)
end
print("done")"#,
      true,
    ),
    // Each reader needs its own index and the same mutable base.
    (
      r#"local function make(a)
  local readers = {}
  do
    local base = 5
    readers.reset = function(x) base = x end
    ::next::
    do
      local index = a
      if a < 1 then goto ready end
      readers[a] = function() return base + index end
      a = a - 1
      goto next
    end
  end
  ::ready:: return readers
end
local r = make(3)
r.reset(10)
print(r[1](), r[3]())"#,
      true,
    ),
    // A backward transfer leaves several nested captures behind.
    (
      r#"local function collect()
  local out = {}
  do
    local i = 0
    local add = 5
    out.bump = function() add = add + 2 end
    ::repeat_item::
    local x = i
    do
      local y = i + 3
      out[i] = function() return add + x + y end
      if i == 3 then goto finish end
      do
        local z = i + 4
        out[-i - 1] = function() return x + y + z end
        i = i + 1
        goto repeat_item
      end
    end
  end
  ::finish::
  return out
end
local f = collect()
f.bump()
print(f[1](), f[2](), f[-3]())"#,
      true,
    ),
    // The compiler can thread a jump through the start of the else arm.
    (
      r#"local function sample(i)
  if i < 0 then
    goto negative
    i = -1
  elseif i == 0 then goto zero
  elseif i < 4 then goto positive
  else
    goto plus
    ::minus:: i = i - 2
    goto exit
    ::plus:: goto minus
    ::exit::
  end
  do return i end
  ::negative:: do return -10 end
  ::positive:: do return 10 end
  ::zero:: return 20
end
print(sample(-2), sample(2), sample(0), sample(7))"#,
      true,
    ),
    // A threaded loop latch can leave declarations without a predecessor.
    (
      r#"local n = 4
do
  goto done
  local abandoned = 42
  n = abandoned
  ::done::
end
while true do
  goto out
  goto retry
  local x = 0
  ::retry::
end
::out::
print(n)"#,
      true,
    ),
    // A jump over two returning arms can enter the suffix at its label.
    (
      r#"local function choose(a, b)
  if a then goto keep end
  if b then return false else return nil end
  error("dead")
  ::keep::
  return 7
end
print(choose(true, true), choose(false, true), choose(false, false))"#,
      true,
    ),
    // The direct branch to add skips an unreachable statement.
    // Losing that arm to the block interpreter changes closure identity.
    (
      r#"local fs, tag = {}, 7
for i = 1, 2 do fs[i] = function() return tag end end
local n = 0
for i = 1, 4 do
  if i % 2 == 0 then
    goto add
    error("unused")
    ::add:: n = n + i
  else
    goto double
    ::subtract:: n = n - 1
    goto done
    ::double:: n = n * 2
    goto subtract
    ::done::
  end
end
print(n, fs[1] == fs[2])"#,
      true,
    ),
    (
      r#"_ENV["goto"] = 7
_ENV["_ENV"] = 8
local t = { ["goto"] = 3, _ENV = 4 }
local function read()
  return _ENV["goto"], _ENV["_ENV"], t["goto"], t._ENV
end
print(read())"#,
      true,
    ),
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
        include_str!("../corpus/fixtures/copied_results.lua"),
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
        include_str!("../corpus/fixtures/tested_locals.lua"),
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
        include_str!("../corpus/fixtures/explicit_choices.lua"),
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
        include_str!("../corpus/fixtures/guarded_exits.lua"),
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
        include_str!("../corpus/fixtures/guard_registers.lua"),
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
        include_str!("../corpus/fixtures/reused_temporaries.lua"),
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
        include_str!("../corpus/fixtures/scope_exits.lua"),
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
        include_str!("../corpus/fixtures/captured_methods.lua"),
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
        include_str!("../corpus/fixtures/shared_paths.lua"),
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
        include_str!("../corpus/fixtures/short_circuit_fallbacks.lua"),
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
        include_str!("../corpus/fixtures/loop_entries.lua"),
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
        include_str!("../corpus/fixtures/closure_receivers.lua"),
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
        include_str!("../corpus/fixtures/loop_bindings.lua"),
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
        include_str!("../corpus/fixtures/lexical_frames.lua"),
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
print(Scan(iter, print, rows, start, nil, 99))
print(Build({key = 13}).out[1][1])"#
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/parallel_results.lua"),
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
        include_str!("../corpus/fixtures/branch_closures.lua"),
        include_str!("../roundtrip/branch_closures_checks.lua"),
        "\nprint(trace)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/guard_calls.lua"),
        include_str!("../roundtrip/guard_calls_checks.lua"),
        "\nprint(calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/shared_operands.lua"),
        include_str!("../roundtrip/shared_operands_checks.lua"),
        "\nprint(calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/loop_lifetimes.lua"),
        include_str!("../roundtrip/loop_lifetimes_checks.lua"),
        "\nprint(sum)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/branch_tables.lua"),
        include_str!("../roundtrip/branch_tables_checks.lua"),
        "\nprint(#calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/branch_captures.lua"),
        include_str!("../roundtrip/branch_captures_checks.lua"),
        "\nprint(result)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/bound_values.lua"),
        include_str!("../roundtrip/bound_values_checks.lua"),
        "\nprint(row.tag)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/threaded_branch_closes.lua"),
        include_str!("../roundtrip/threaded_branch_closes_checks.lua"),
        "\nprint(value)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/captured_initializers.lua"),
        include_str!("../roundtrip/captured_initializers_checks.lua"),
        "\nprint(#log)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/local_assignment_copies.lua"),
        include_str!("../roundtrip/local_assignment_copies_checks.lua"),
        "\nprint(total)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/captured_operands.lua"),
        include_str!("../roundtrip/captured_operands_checks.lua"),
        "\nprint(out[3])"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/closure_arm_exits.lua"),
        include_str!("../roundtrip/closure_arm_exits_checks.lua"),
        "\nprint(#callbacks)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/branch_local_lifetimes.lua"),
        include_str!("../roundtrip/branch_local_lifetimes_checks.lua"),
        "\nprint(reason)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/single_pass_loops.lua"),
        include_str!("../roundtrip/single_pass_loops_checks.lua"),
        "\nprint(text)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/comparison_bindings.lua"),
        include_str!("../roundtrip/comparison_bindings_checks.lua"),
        "\nprint(steps)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/record_assignment_order.lua"),
        include_str!("../roundtrip/record_assignment_order_checks.lua"),
        "\nprint(record.count)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/short_circuit_literals.lua"),
        include_str!("../roundtrip/short_circuit_literals_checks.lua"),
        "\nprint(state.record.count)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/arithmetic_operand_slots.lua"),
        include_str!("../roundtrip/arithmetic_operand_slots_checks.lua"),
        "\nprint(out.pos)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/short_circuit_call_arguments.lua"),
        include_str!("../roundtrip/short_circuit_call_arguments_checks.lua"),
        "\nprint(calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/branch_result_groups.lua"),
        include_str!("../roundtrip/branch_result_groups_checks.lua"),
        "\nprint(root.data)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/choice_field_tests.lua"),
        include_str!("../roundtrip/choice_field_tests_checks.lua"),
        "\nprint(b)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/assignment_frames.lua"),
        include_str!("../roundtrip/assignment_frames_checks.lua"),
        "\nprint(#history)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/loop_scopes.lua"),
        include_str!("../roundtrip/loop_scopes_checks.lua"),
        "\nprint(calls)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/guard_operands.lua"),
        include_str!("../roundtrip/guard_operands_checks.lua"),
        "\nprint(visits)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/ordered_store_frames.lua"),
        include_str!("../roundtrip/ordered_store_frames_checks.lua"),
        "\nprint(computed)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/nested_list_values.lua"),
        include_str!("../roundtrip/nested_list_values_checks.lua"),
        "\nprint(node.value)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/nested_call_frames.lua"),
        include_str!("../roundtrip/nested_call_frames_checks.lua"),
        "\nprint(out.result)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/guard_bindings.lua"),
        include_str!("../roundtrip/guard_bindings_checks.lua"),
        "\nprint(seen)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/threaded_branches.lua"),
        include_str!("../roundtrip/threaded_branches_checks.lua"),
        "\nprint(out.item)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/branch_slots.lua"),
        include_str!("../roundtrip/branch_slots_checks.lua"),
        "\nprint(w)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/result_slots.lua"),
        include_str!("../roundtrip/result_slots_checks.lua"),
        "\nprint(out.first)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/upvalue_fields.lua"),
        include_str!("../roundtrip/upvalue_fields_checks.lua"),
        "\nprint(out.size)"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/captured_bindings.lua"),
        include_str!("../roundtrip/captured_bindings_checks.lua"),
        "\nprint(out.sum(5))"
      ),
      true,
    ),
    (
      concat!(
        include_str!("../corpus/fixtures/explicit_writes.lua"),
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
        include_str!("../corpus/fixtures/captured_calls.lua"),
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
        include_str!("../corpus/fixtures/local_groups.lua"),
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
        include_str!("../corpus/fixtures/closing_branches.lua"),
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
        include_str!("../corpus/fixtures/closure_frames.lua"),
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
        include_str!("../corpus/fixtures/forward_closures.lua"),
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
    // A conditional goto crosses an inner loop and resumes the outer one.
    (
      r#"local function filter(t, keys)
  local n=0
  for i=1,#t do
    for _,key in ipairs(keys) do
      if t[i] == key then goto skip end
    end
    n=n+1
    ::skip::
  end
  return n
end
print(filter({4,5,6},{4,6}))"#,
      true,
    ),
    // A goto reaches a label immediately after a return.
    (
      r#"local function first(t, key)
  for i, row in ipairs(t) do
    if row == key then goto found end
  end
  do return 0 end
  ::found::
  return key
end
print(first({4,5,6},5))"#,
      true,
    ),
    // A backward edge out of a loop re-enters the enclosing block.
    (
      r#"local function walk(root)
  local current = root
  ::next_node::
  local children = current.children
  for _, child in ipairs(children) do
    if child.ready then
      current = child
      goto next_node
    end
  end
  return current.name
end
print(walk({children={{ready=true,name="leaf",children={}}}}))"#,
      true,
    ),
    // An assignment precedes the jump to an enclosing iterator.
    (
      r#"local function find(keys, values)
  local out = {}
  for i, v in ipairs(values) do
    for j,k in ipairs(keys) do
      if k == v then out[j] = i goto continue end
    end
    out[i]=v
    ::continue::
  end
  return out[1],out[2]
end
print(find({5,6},{5,8}))"#,
      true,
    ),
    // A jump to the next iteration is followed by a jump over the else.
    (
      r#"local function tally(t)
  local i, n = 1, 0
  while true do
    local val = t[i]
    if not val then break end
    if val < 0 then
      i = i + 1
      goto again
    else
      n = n + val
      i = i + 1
    end
    ::again::
  end
  return n
end
print(tally({-2,3,4}))"#,
      true,
    ),
    // The continuation after a nested goto must appear only once.
    (
      r#"local function score(t)
  local n,i = 0,1
  while true do
    local row=t[i]
    i=i+1
    if not row then break end
    if row.skip then goto step end
    local key=row[1]
    if key then
      local item=row[2]
      if item then
        if item>0 then
          n=n+item
          goto step
        end
      end
      print(key)
    end
    local extra=row[3]
    if extra then n=n+extra end
    ::step::
  end
  return n
end
print(score({{1,2,3},{skip=true},{2,-1,3}}))"#,
      true,
    ),
  ];
  // A forward goto can skip its block's close before the iterator label.
  // The captured slot immediately follows the iterator variables.
  let skipped_close = r#"local function collect(items,check)
  local found={}
  for _,item in ipairs(items) do
    if item.skip then goto done end
    if item.kind=="a" or item.kind=="b" or item.kind=="c" then
      local skip
      check(item,function() skip=true end)
      if skip then goto done end
    end
    if item.kind=="d" or item.kind=="e" then goto done end
    local name=string.upper(item.name)
    if name then found[name]=true end
    ::done::
  end
  return found
end
local t=collect({{kind="a"},{kind="d"},{name="y"}},function(item,f) f() end)
print(t.Y)"#;
  // An early jump to a while header can come from a trailing label.
  let while_label = r#"local function scan(list, keep, limit)
  local n, i = 0, 1
  while i <= #list do
    local x = list[i]
    if x < 0 then
      if x == -1 and keep then
        if n >= limit then break end
        n = n + 1
        i = i + 1
        goto again
      end
      break
    end
    n = n + x
    i = i + 1
    ::again::
  end
  return n
end
print(scan({-1, -2, 8}, true, 4))"#;
  // A forward label at the until test stays in scope with the tested key.
  let repeat_label = r#"local function lookup(next_item, accept)
  repeat
    local key, value = next_item()
    if key == "retry" then
      if accept(value) then goto again end
      return -1
    end
    if key == "wait" then
      accept(value)
      goto again
    end
    do return value end
    ::again::
  until not key
end
print(lookup(function() return "ok", 3 end))"#;
  // A backward goto restarts the initializer without hoisting it.
  let restart = r#"local function skip(text)
  local pos = 1
  ::again::
  local ch = text:sub(pos, pos)
  if ch == "" then return nil end
  if ch == " " or ch == "-" then
    pos = pos + 1
    goto again
  end
  return text:sub(pos)
end
print(skip("- a"))"#;
  // A backward jump to the top of a while crosses a declaration, even
  // though no nested function captures the local.
  let restart_iteration = r#"local function count(values, observe)
  local i, total = 1, 0
  while true do
    ::again::
    observe(i)
    local n = values[i]
    if not n then break end
    if n < 0 then
      i = i + 1
      goto again
    end
    total = total + n
    i = i + 1
  end
  return total
end
print(count({-1, 3}, function() end))"#;
  // The callee and table receiver must introduce upvalues in that order.
  let computed_key = r#"local t = {}
local function save(value)
  local key = string.lower(value)
  t[key] = value
end
save("A")
print(t.a)"#;
  // The two closures created on one visit share a native upvalue.
  // A backward goto starts a new lifetime on the next visit.
  let shared_upvalue = r#"local function make()
  local out = {}
  do
    local step = 1
    ::again::
    local count = step * 10
    out[step] = function() return count end
    if step > 4 then goto done end
    out[step + 1] = function() count = count + 1 end
    step = step + 2
    goto again
  end
  ::done::
  return out
end
local fs = make()
local id = debug.upvalueid
fs[2]()
print(fs[1](), fs[3](), fs[5](), id(fs[1], 1) == id(fs[2], 1), id(fs[1], 1) == id(fs[3], 1))"#;
  // Both failed tests enter the block skipped by a single goto.
  let shared_entry = r#"local function fold(flag, item, update)
  if flag then
    local x = item:lower()
    if x == "foo" and item == "FOO" then goto done end
  end
  local v = update(item)
  print(v)
  ::done::
end
fold(true, "foo", string.upper)"#;
  // Each initializer needs the same two slots. Nesting the second
  // one in an else would extend the lifetime of the first pair.
  let adjacent_scopes = r#"local function scan(next_pair, keep)
  local total = 0
  while keep() do
    do
      local n, weight = next_pair()
      if n < 0 then
        total = total - weight
        goto skip
      end
    end
    do
      local k, add = next_pair()
      if k == 0 then
        total = total + add
        goto skip
      end
    end
    if total < 0 then goto skip end
    total = total + 1
    ::skip::
  end
  return total
end
local n = 0
print(scan(function() n=n+1 return n-2, n end, function() return n < 5 end))"#;
  // A goto followed by a break has two transfers of its own, even
  // when the surrounding branch jumps to the same loop header.
  let goto_before_break = r#"local function collect(values)
  local i, sum = 1, 0
  while i <= #values do
    local x = values[i]
    if x > 0 then
      if x > 1 then
        sum = sum + x
        i = i + 1
        goto again
      end
      break
    else
      i = i + 1
    end
    ::again::
  end
  return sum
end
print(collect({-1,3,1,4}))"#;
  let reuse = reuse::CASES
    .iter()
    .chain(reuse::WEAK_REFERENCES)
    .map(|&program| (program, true));
  let iteration_captures = iteration_capture_cases();
  let readable_cases: Vec<_> = readable::CASES
    .iter()
    .chain([
      &iterator_guards::CASE,
      &loop_headers::CASE,
      &loop_transfers::CASE,
    ])
    .map(|case| {
      (
        format!("{}\n{}", case.program, case.exercise),
        case.inspect,
        None,
      )
    })
    .chain(
      readable::MODULES
        .iter()
        .map(|case| (case.program.to_owned(), case.inspect, Some(case.exercise))),
    )
    .collect();
  let programs = cases
    .into_iter()
    .chain(
      readable_cases
        .iter()
        .map(|(code, ..)| (code.as_str(), true)),
    )
    .chain(iteration_captures.iter().map(|code| (code.as_str(), true)))
    .chain(
      [
        while_label,
        repeat_label,
        restart,
        restart_iteration,
        skipped_close,
        computed_key,
        adjacent_scopes,
        goto_before_break,
      ]
      .map(|code| (code, true)),
    )
    .chain(reuse)
    .chain(extra.iter().copied())
    .map(|(code, exact)| (code, exact, false))
    .chain([(shared_entry, true, true), (shared_upvalue, false, true)]);
  for (code, exact, needs_solver) in programs {
    fs::write(&source, code)?;
    let case = readable_cases.iter().find(|(program, ..)| code == program);
    let driver = dir.path().join("exercise.lua");
    let exercise = case.and_then(|(_, _, exercise)| *exercise);
    if let Some(script) = exercise {
      fs::write(&driver, format!("dofile(arg[1])\n{script}"))?;
    }
    let run = |path: &Path| {
      if exercise.is_some() {
        checked(Command::new(lua).arg(&driver).arg(path))
      } else {
        execute(lua, path)
      }
    };
    for stripped in [false, true] {
      let mut compile = Command::new(&compiler);
      if stripped {
        compile.arg("-s");
      }
      checked(compile.arg("-o").arg(&input).arg(&source))?;
      let expected =
        run(&input).with_context(|| format!("original script on Lua {release}\n{code}"))?;
      let mut roundtrip = command();
      roundtrip
        .args(["--roundtrip", "--lua-version", release, "--luac"])
        .arg(&compiler)
        .arg("--solve");
      if exact {
        roundtrip.arg("--require-identical");
      }
      let result = checked(roundtrip.arg(&input))
        .with_context(|| format!("round trip on Lua {release}\n{code}"))?;
      let row: serde_json::Value = serde_json::from_slice(&result)?;
      assert_eq!(row["binary_identical"], true);
      assert_eq!(row["lua_version"], version);
      for (opt, solve) in [("-O0", false), ("-O3", false)]
        .into_iter()
        .chain(needs_solver.then_some(("-O0", true)))
      {
        let mut render = command();
        render.args([opt, "--luac"]).arg(&compiler);
        if solve {
          render.arg("--solve");
        }
        let bytes = checked(render.arg(&input))?;
        if opt == "-O3" {
          if let Some((_, inspect, _)) = case {
            inspect(std::str::from_utf8(&bytes)?, stripped);
          }
        }
        if exact && opt == "-O0" && solve == needs_solver {
          let text = String::from_utf8_lossy(&bytes);
          assert!(text.contains("-- Executable bytecode: identical"), "{text}");
        }
        fs::write(&recovered, &bytes)?;
        assert_eq!(
          run(&recovered)?,
          expected,
          "{}",
          String::from_utf8_lossy(&bytes)
        );
      }
    }
  }
  Ok(())
}
