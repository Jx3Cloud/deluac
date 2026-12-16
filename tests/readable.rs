#![cfg(feature = "lua51")]

use anyhow::Result;
use deluac_core::Chunk;
use deluac_decompiler::source::{render_source, OptimizationLevel};
use deluac_vm::Lua;

fn check(
  program: &str,
  execute: impl Fn(&[u8]) -> Result<String>,
  inspect: impl Fn(&str),
) -> Result<()> {
  let lua = Lua::new();
  let function = lua.load(program).into_function()?;
  for strip in [false, true] {
    let bytes = function.dump(strip);
    let chunk = Chunk::decode(&bytes)?;
    let expected = execute(&bytes)?;
    for level in [OptimizationLevel::Roundtrip, OptimizationLevel::Readable] {
      let mut source = Vec::new();
      render_source(&chunk, &mut source, level)?;
      let source = String::from_utf8(source)?;
      assert_eq!(execute(source.as_bytes())?, expected, "{level:?}\n{source}");
      if level == OptimizationLevel::Readable {
        inspect(&source);
      }
    }
  }
  Ok(())
}

fn check_functions(program: &str, exercise: &str, inspect: impl Fn(&str)) -> Result<()> {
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
    |source| {
      assert!(source.contains("while "), "{source}");
      assert!(!source.contains("local code ="), "{source}");
    },
  )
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
    |source| {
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
  let exercise = r#"
    function before() end
    local a, b = Capture()
    return tostring(Maybe(false)) .. Maybe(true) .. tostring(a) .. b
  "#;
  check_functions(program, exercise, |source| {
    assert!(source.contains("nil"), "{source}");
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
  check_functions(program, exercise, |source| {
    assert!(
      source.contains(" < ") && !source.contains("return true"),
      "{source}"
    );
    assert!(source.contains("return not not "), "{source}");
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
  check_functions(program, exercise, |source| {
    assert!(
      source.contains(r#"{ name = "Lua", version = 5, ready = false }"#),
      "{source}"
    );
    assert!(source.contains(".key = 2"), "{source}");
  })
}
