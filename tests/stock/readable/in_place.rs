//! Return a fresh result in its original slot while preserving callback lifetimes.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Plain(t, read, make)
    t.store = make()
    local a = t.value
    local n = 1
    local result = read(a)
    return result
  end
  function Choice(t, read, make, yes)
    t.store = make()
    local a = t.value
    local n = 1
    if yes then
      local result = "left " .. read(a)
      return result
    end
    local result = "right " .. read(a)
    return result
  end
  function InPlace(t, read, make)
    t.store = make()
    local a = t.value
    local n = 1
    local result = { read(a) }
    return result
  end
  function Hold(t, read, make)
    t.store = make()
    local a = t.value
    local n = 1
    local result = read(a)
    t.save = function() return result end
    result = read(result)
    return result
  end
  function Index(t, read, make)
    t.store = make()
    local a = t.value
    local n = 1
    local result = 10 - read(a) / 2
    return result
  end
  function Created(t, read, make)
    t.store = make()
    local a = t.value
    local n = 1
    local result = read(a, read(1), read(2), read(3))
    return result
  end
  function Arg(t, read, make,...)
    t.store = make()
    local a = t.value
    local n = 1
    local result = ...
    return result
  end
  function One(t, read, make)
    t.store = make()
    local a = t.value
    local n = 1
    local result
    result = read(a)
    return result
  end
  function Lambda(t, read, make)
    t.store = make()
    local a = t.value
    local n = 1
    local result = function() return read(a) end
    return result
  end
"#,
  exercise: r#"
  local t = { value = 8 }
  local function make() return {} end
  local function one(expected, ...)
    assert(select('#', ...) == 1)
    assert((...) == expected)
  end
  local calls = 0
  local function read(v)
    calls = calls + 1
    return v + 1, false, "third"
  end
  one(9, Plain(t, read, make))
  one(nil, Plain(t, function() end, make))
  one(false, Plain(t, function() return false, 9 end, make))
  one("left 9", Choice(t, read, make, true))
  one("right 9", Choice(t, read, make, false))
  local list = InPlace(t, read, make)
  assert(#list == 3 and list[1] == 9 and list[2] == false and list[3] == "third")
  one(10, Hold(t, read, make))
  assert(t.save() == 10)
  one(5.5, Index(t, read, make))
  one(9, Created(t, read, make))
  one(nil, Arg(t, read, make))
  one(false, Arg(t, read, make, false, 9))
  one(9, One(t, read, make))
  local fn = Lambda(t, read, make)
  assert(fn() == 9)
  return tostring(calls)
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in ["Plain", "Choice", "InPlace", "Index", "Created"] {
    let text = function(source, name);
    assert_eq!(text.matches("local ").count(), 2, "{text}");
  }
  for name in ["Hold", "One"] {
    let text = function(source, name);
    assert_eq!(text.matches("local ").count(), 3, "{text}");
    if !stripped {
      assert!(text.contains("return result"), "{text}");
    }
  }
  assert!(function(source, "Plain").contains("return ("), "{source}");
  assert!(function(source, "Arg").contains("return (...)"), "{source}");
  assert!(
    function(source, "InPlace").contains("return { "),
    "{source}"
  );
  assert!(
    function(source, "Choice").contains("return \"left \" .."),
    "{source}"
  );
  assert!(
    function(source, "Lambda").contains("return function("),
    "{source}"
  );
}
