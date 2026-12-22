#![cfg(feature = "lua51")]

use anyhow::Result;
use deluac_core::Chunk;
use deluac_decompiler::inspection::Normalized;
use deluac_decompiler::source::{OptimizationLevel, SourceOptions};
use deluac_vm::Lua;

#[path = "stock/readable.rs"]
mod readable;

#[test]
fn readable_source_preserves_effects_and_result_counts() -> Result<()> {
  for case in readable::CASES.iter().chain(readable::MODULES) {
    check_functions(case.program, case.exercise, case.inspect)?;
  }
  Ok(())
}

#[test]
fn a_reassigned_loop_index_does_not_identify_a_sequence() -> Result<()> {
  // Lua 5.5 makes this variable constant. Exercise the writable
  // version here with the embedded 5.1 interpreter.
  check_functions(
    r#"
    function Find(seq)
      for i = 1, #seq do
        i = i + 1
        local x = seq[i]
        if x then return x end
      end
    end
    function Reassign(data, alt)
      local t = {}
      for k, v in pairs(data) do
        k = alt
        t[k] = v
      end
      return t
    end
    "#,
    r#"
    assert(Reassign({x = 7}, "y").y == 7)
    return Find({"skip", "found"})
    "#,
    |source, stripped| {
      if stripped {
        assert!(!source.contains("item"), "{source}");
        assert!(!source.contains("entries"), "{source}");
      }
    },
  )
}

#[test]
fn a_return_slot_and_a_later_capture_have_separate_bindings() -> Result<()> {
  let lua = Lua::new();
  let program = r#"
    local function choose(flag, box, visit)
      if box.available == false then
        box.refresh()
        return flag and -1 or {}
      end
      if flag then
        local a, b = box.read()
        return a[1] + b[1]
      end
      local chosen = false
      visit(function(value) chosen = value end)
      return chosen
    end
    return choose
  "#;
  let mut chunk = Chunk::decode(&lua.load(program).into_function()?.dump(false))?;
  for stripped in [false, true] {
    if stripped {
      chunk.strip_debug();
    }
    let options = SourceOptions {
      optimization: OptimizationLevel::Readable,
      ..Default::default()
    };
    let mut source = Vec::new();
    Normalized::new(&chunk, 0, &options)?
      .lift()
      .render(&mut source)?;
    let text = String::from_utf8(source)?;
    // The branch owns both results of read. The closure needs a
    // fresh binding after the branch, even without debug names.
    for suffix in [".read()", " = false"] {
      assert!(
        text
          .lines()
          .any(|line| line.trim_start().starts_with("local ") && line.ends_with(suffix)),
        "{text}"
      );
    }
    let choose: deluac_vm::mlua::Function = lua.load(text).eval()?;
    lua
      .load(
        r#"
      local choose = ...
      local box = {read = function() return {3}, {4} end}
      assert(choose(true, box) == 7)
      assert(choose(false, box, function(set) set(13) end) == 13)
      box.available, box.refresh = false, function() end
      assert(choose(true, box) == -1)
      assert(type(choose(false, box)) == "table")
    "#,
      )
      .call::<_, ()>(choose)?;
  }
  Ok(())
}

#[test]
fn reusing_a_captured_register_respects_luas_local_limit() -> Result<()> {
  // Only the middle slot is captured. Declaring all three names afresh
  // at every close can exceed the function's 200-local limit.
  let group = "do local a={} local b={} local c={} emit(a,b,c) save(function() return b end) end\n";
  let program = format!("function Build(emit,save)\n{}end", group.repeat(90));
  check_functions(
    &program,
    r#"
    local values,readers={},{}
    Build(function(a,b,c)
      assert(a~=b and b~=c)
      values[#values+1]=b
    end,function(fn) readers[#readers+1]=fn end)
    assert(#readers==90)
    for i,reader in ipairs(readers) do
      assert(reader()==values[i])
      if i>1 then assert(reader()~=values[i-1]) end
    end
    return tostring(#readers)
  "#,
    |_, _| {},
  )
}

#[test]
fn a_debug_name_must_start_at_its_declaration() -> Result<()> {
  let lua = Lua::new();
  let bytes = lua
    .load(
      r#"
    if enabled then
      local client = open(1)
      use(client)
      use(client)
    else
      local server = open(2)
      use(server)
      use(server)
    end
  "#,
    )
    .into_function()?
    .dump(false);
  let mut chunk = Chunk::decode(&bytes)?;
  let render = |chunk: &Chunk, optimization| -> Result<String> {
    let options = SourceOptions {
      optimization,
      ..Default::default()
    };
    let mut text = Vec::new();
    Normalized::new(chunk, 0, &options)?
      .lift()
      .render(&mut text)?;
    Ok(String::from_utf8(text)?)
  };
  let roundtrip = render(&chunk, OptimizationLevel::Roundtrip)?;
  let readable = render(&chunk, OptimizationLevel::Readable)?;
  assert!(
    readable.contains("local client") && readable.contains("local server"),
    "{readable}"
  );
  // A plausible spelling with a lifetime that starts inside a call is
  // insufficient evidence. Keep the other arm's independently verified name.
  chunk.main.locals[0].1 += 1;
  let changed = render(&chunk, OptimizationLevel::Readable)?;
  assert!(
    !changed.contains("client") && changed.contains("local server"),
    "{changed}"
  );
  assert_eq!(render(&chunk, OptimizationLevel::Roundtrip)?, roundtrip);
  let compile = |text: &str| -> Result<Chunk> {
    Ok(Chunk::decode(&lua.load(text).into_function()?.dump(false))?)
  };
  assert!(compile(&readable)?
    .main
    .same_prototype_code(&compile(&changed)?.main));
  Ok(())
}

fn check(
  program: &str,
  execute: impl Fn(&[u8]) -> Result<String>,
  inspect: impl Fn(&str, bool),
) -> Result<()> {
  let lua = Lua::new();
  let bytes = lua.load(program).into_function()?.dump(false);
  let mut chunk = Chunk::decode(&bytes)?;
  for strip in [false, true] {
    // Lua 5.1's lua_dump ignores the strip flag. Remove debug tables in
    // the decoded chunk so both the lifter and the VM see stripped input.
    if strip {
      chunk.strip_debug();
    }
    let expected = execute(&chunk.encode(chunk.layout)?)?;
    for level in [OptimizationLevel::Roundtrip, OptimizationLevel::Readable] {
      let mut source = Vec::new();
      let options = SourceOptions {
        optimization: level,
        ..Default::default()
      };
      let input = Normalized::new(&chunk, 0, &options)?;
      let tree = input.lift();
      let stats = tree.statistics();
      assert!(stats.block_prototypes.is_empty(), "{stats:?}");
      assert!(stats.layout_retries.is_empty(), "{stats:?}");
      tree.render(&mut source)?;
      let source = String::from_utf8(source)?;
      assert_eq!(execute(source.as_bytes())?, expected, "{level:?}\n{source}");
      if level == OptimizationLevel::Readable {
        inspect(&source, strip);
      }
    }
  }
  Ok(())
}

fn check_functions(program: &str, exercise: &str, inspect: impl Fn(&str, bool)) -> Result<()> {
  check(
    program,
    |bytes| {
      let lua = Lua::new();
      lua.load(bytes).exec()?;
      Ok(lua.load(exercise).eval()?)
    },
    inspect,
  )
}

#[test]
fn a_loop_with_an_early_return_needs_only_the_original_globals() -> Result<()> {
  let program = r#"
    while true do
      local n = read()
      if n == nil then return end
      if n ~= 0 then write(n) end
    end
  "#;
  check(
    program,
    |bytes| {
      let lua = Lua::new();
      let env = lua
        .load(
          r#"
          local input, i = {3, 0, false, 7}, 0
          local env = { output = "" }
          function env.read()
            i = i + 1
            assert(i <= 5)
            return input[i]
          end
          function env.write(n) env.output = env.output .. tostring(n) end
          return env
          "#,
        )
        .eval::<deluac_vm::mlua::Table>()?;
      lua.load(bytes).set_environment(env.clone()).exec()?;
      Ok(env.get("output")?)
    },
    |source, _| {
      assert!(source.contains("while true do\n  local "), "{source}");
      assert!(!source.contains("repeat"), "{source}");
      assert!(!source.contains("local code ="), "{source}");
    },
  )
}

#[test]
fn a_shared_loop_exit_still_evaluates_the_comparisons_once() -> Result<()> {
  let program = r#"
    function Run(read, a, b)
      local i = 0
      local x
      while true do
        x = read()
        if x == 1 then
          i = i + 1
        elseif x == a or x == b then
          break
        else
          break
        end
      end
      return i
    end
  "#;
  let exercise = r#"
    local log = ""
    local mt = { __eq = function(x, y) log = log .. y.id return x.id == y.id end }
    local function item(id) return setmetatable({id = id}, mt) end
    for _, id in ipairs({"a", "b", "c"}) do
      local n = 0
      local function read()
        n = n + 1
        if n == 1 then return 1 end
        assert(n == 2)
        return item(id)
      end
      assert(Run(read, item("a"), item("b")) == 1)
    end
    assert(log == "aabab", log)
    return log
  "#;
  check_functions(program, exercise, |source, _| {
    assert!(source.contains("do local _ = "), "{source}");
    assert!(!source.contains("then\n  end"), "{source}");
  })
}

#[test]
fn a_direct_post_test_loop_stays_compact() -> Result<()> {
  let program = r#"
    function Run(n)
      while true do
        n = n - 1
        if n < 0 then return -1 end
        if n == 0 then break end
      end
      return n
    end
  "#;
  check_functions(program, "return Run(0) .. ',' .. Run(3)", |source, _| {
    assert!(
      source.contains("repeat\n") && source.contains("until "),
      "{source}"
    );
    assert!(!source.contains("break"), "{source}");
  })
}

#[test]
fn a_fresh_nil_can_be_replaced_with_the_first_value() -> Result<()> {
  // A call before the declaration forces Lua 5.1 to emit LOADNIL too.
  let program = "before()\nlocal a = nil\na = 1\nuse(a)\nuse(a)";
  check(
    program,
    |bytes| {
      let lua = Lua::new();
      lua
        .load("log = ''\nfunction before() log = 'start' end\nfunction use(v) log = log .. v end")
        .exec()?;
      lua.load(bytes).exec()?;
      Ok(lua.load("return log").eval()?)
    },
    |source, _| {
      assert!(!source.contains("nil"), "{source}");
      assert!(
        source
          .lines()
          .any(|l| l.starts_with("local ") && l.ends_with(" = 1")),
        "{source}"
      );
    },
  )
}

#[test]
fn a_shared_nil_instruction_can_declare_live_and_dead_bindings() -> Result<()> {
  let program = r#"
    function Both()
      before()
      local a, b = nil, nil
      a, b = 1, 2
      use(a, b)
      use(a, b)
    end
    function Partial(flag)
      before()
      local a, b = nil, nil
      a = 1
      if flag then b = 2 end
      use(a, b)
      use(a, b)
    end
    function Capture()
      before()
      local a, b = nil, nil
      local function read() return b end
      a = 1
      use(a, read())
      b = 2
      use(a, read())
    end
    function ReadBeforeWrite()
      before()
      local a, b = nil, nil
      a, b = 1, a
      use(a, b)
    end
  "#;
  let exercise = r#"
    local log = ""
    function before() log = log .. "/" end
    function use(a, b) log = log .. tostring(a) .. tostring(b) end
    Both()
    Partial(false)
    Partial(true)
    Capture()
    ReadBeforeWrite()
    return log
  "#;
  check_functions(program, exercise, |source, _| {
    let local = || {
      source
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("local "))
    };
    assert!(local().any(|l| l.ends_with(" = 1, 2")), "{source}");
    assert_eq!(
      local().filter(|l| l.ends_with(" = 1")).count(),
      2,
      "{source}"
    );
    assert!(!local().any(|l| l.ends_with(" = nil")), "{source}");
  })
}

#[test]
fn preserves_nil_seen_on_a_branch_or_through_a_capture() -> Result<()> {
  let program = r#"
    function Maybe(flag)
      before()
      local value = nil
      if flag then value = 1 end
      return value
    end
    function Capture()
      before()
      local value = nil
      local function read() return value end
      local initial = read()
      value = 1
      return initial, read()
    end
  "#;
  let exercise = r##"
    local calls = 0
    function before() calls = calls + 1 end
    local a, b = Capture()
    assert(select("#", Maybe(false)) == 1 and Maybe(false) == nil)
    assert(select("#", Maybe(nil)) == 1 and Maybe(nil) == nil)
    assert(Maybe(0) == 1 and Maybe(true) == 1 and a == nil and b == 1)
    assert(calls == 7)
    return tostring(Maybe(false)) .. Maybe(true) .. tostring(a) .. b
  "##;
  check_functions(program, exercise, |source, _| {
    let (maybe, capture) = source.split_once("function Capture(").unwrap();
    assert!(
      !maybe.contains("local ") && !maybe.contains("if ") && maybe.contains(" and 1 or nil"),
      "{maybe}"
    );
    let declarations = capture
      .lines()
      .map(str::trim)
      .filter(|line| line.starts_with("local ") && !line.contains('=') && !line.contains('('));
    assert_eq!(declarations.count(), 1, "{capture}");
  })
}

#[test]
fn terminal_choices_preserve_truthiness_effects_and_return_counts() -> Result<()> {
  let program = r#"
    function Less(a, b)
      if a < b then return true else return false end
    end
    function Present(x)
      if x then return true end
      return false
    end
    function Empty(x)
      if probe(x) then return false else return true end
    end
    function Result(fail, ...)
      if fail then return nil, "error" else return produce(...) end
    end
    function Select(x)
      if x then return x else return produce() end
    end
    function First(...)
      local flag = true
      return flag and ...
    end
    function Construct()
      return {produce()} and false
    end
  "#;
  let exercise = r#"
    local events = ""
    function probe(x) events = events .. "p" return x end
    function produce(...) events = events .. "f" return nil, false, ... end
    assert(Less(1, 2) and not Less(2, 2))
    assert(Present(0) == true and Present(nil) == false)
    assert(Empty(0) == false and Empty(false) == true)
    assert(select('#', Result(true, 3)) == 2)
    assert(select('#', Result(false, 3)) == 3)
    assert(select('#', Select(false)) == 2)
    assert(Select("yes") == "yes")
    assert(select('#', First(nil, 2)) == 1 and select('#', First()) == 1)
    assert(Construct() == false)
    return events
  "#;
  check_functions(program, exercise, |source, _| {
    assert!(
      source.contains(" < ") && !source.contains("return true"),
      "{source}"
    );
    assert!(
      source.contains(" and true or false") && !source.contains("not not "),
      "{source}"
    );
    assert!(source.contains("return not probe("), "{source}");
    assert!(source.contains("end\n  return produce(...)"), "{source}");
    assert!(source.contains("return (...)"), "{source}");
  })
}

#[test]
fn combines_private_literal_fields_but_preserves_observable_stores() -> Result<()> {
  let program = r#"
    function Record()
      local t = {}
      t.name = "Lua"
      t.version = 5
      t.ready = false
      return t
    end
    function Build(observe)
      local t = {}
      t.self = t
      t.first = observe(t)
      t.second = observe(t)
      t.first = 3
      return t
    end
    function Update()
      local t = {}
      t.key = false
      t.key = 2
      t[1] = 3
      return t
    end
  "#;
  let exercise = r#"
    local record, changes = Record(), Update()
    assert(record.ready == false)
    assert(changes.key == 2 and changes[1] == 3)
    local seen = ""
    local t = Build(function(t)
      assert(t == t.self)
      seen = seen .. tostring(t.first)
      return 2
    end)
    assert(t.first == 3 and t.second == 2)
    return record.name .. record.version .. seen
  "#;
  check_functions(program, exercise, |source, _| {
    assert!(
      source.contains(r#"{ name = "Lua", version = 5, ready = false }"#),
      "{source}"
    );
    assert!(source.contains(".key = 2"), "{source}");
  })
}
