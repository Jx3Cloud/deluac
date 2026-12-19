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
  function Publish(create, options)
    local item = create()
    item.ready = options.ready
    local exported = item
    return exported
  end
  function Install(create, options)
    local item = create()
    function item.read() return options.ready end
    local exported = item
    return exported
  end
  function Configure(create, key, get)
    local item = create()
    item[key] = get()
    local exported = item
    return exported
  end
  function Activate(create)
    local item = create()
    item.ready = true
    local exported = item
    return exported
  end
  function Score(item)
    if item and item.count then return item.count * 2 + (item.bonus or 5) end
  end
  function ReadScore(get, item)
    if get(item) then
      local result = get(item).count * 2 + (item.bonus or 5)
      return result
    end
  end
  function SaveScore(item, save)
    local result
    save(function() return result end)
    if item then result = item.count * 2 + (item.bonus or 5) return result end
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
  local options, target = { ready = false }, {}
  local function create() return target, "extra" end
  one(target, Publish(create, options))
  assert(target.ready == false)
  one(target, Install(create, options))
  assert(target.read() == false)
  options.ready = true
  assert(target.read() == true)
  one(target, Configure(create, "count", function() return 7, 8 end))
  assert(target.count == 7)
  one(target, Activate(create))
  assert(target.ready == true)
  local trace, saved = "", nil
  local count = setmetatable({}, {
    __mul = function(_, n) trace = trace .. "M" return 3 * n end,
  })
  local item = setmetatable({}, {
    __index = function(_, key)
      trace = trace .. key
      if key == "count" then return count end
      return false
    end,
  })
  assert(select('#', Score(false)) == 0)
  one(11, Score(item))
  assert(trace == "countcountMbonus")
  trace = ""
  one(11, ReadScore(function(x) trace = trace .. "R" return x, 7 end, item))
  assert(trace == "RRcountMbonus")
  one(11, SaveScore(item, function(f) saved = f end))
  assert(saved() == 11)
  return tostring(calls)
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in ["Publish", "Install", "Configure"] {
    let body = function(source, name);
    assert_eq!(body.matches("local ").count(), 1, "{body}");
    if !stripped {
      assert!(body.contains("return item"), "{body}");
    }
  }
  let activate = function(source, "Activate");
  assert_eq!(activate.matches("local ").count(), 2, "{activate}");
  for name in ["Score", "ReadScore"] {
    let body = function(source, name);
    assert!(
      !body.contains("local ") && body.contains(".count * 2 + ("),
      "{body}"
    );
  }
  let saved = function(source, "SaveScore");
  assert!(saved.contains("local ") && saved.contains(" = "), "{saved}");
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
