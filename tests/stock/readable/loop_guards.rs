//! The same entry and exit conditions can have different jump layouts.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Count(n, f)
    repeat
      if n == 0 then break end
      f(n)
      n = n - 1
    until false
    return n
  end
  function Again(x, next)
    while x do
      x = next()
      if not x then break end
    end
    return x
  end
  function All(x, y, next)
    while x and y do
      x, y = next()
      if not x or not y then break end
    end
    return x, y
  end
  function Start(x, y, f)
    while x and y do
      if x then f(1) end
      x, y = f(2)
    end
  end
  function Changed(x, f)
    while x do
      x = f(1)
      if x then f(2) end
    end
  end
  function Look(t, f)
    while t.on do
      f(1)
      if not t.on then break end
    end
  end
  function Test(x, y, f)
    while x == y do
      f(1)
      if x ~= y then break end
    end
  end
  function Capture(x, f)
    local function reset() x = nil end
    while x do
      f(1, reset)
      if x then f(2) end
    end
  end
  function Skip(n, f)
    for i = 1, n do
      local keep = false
      repeat
        if i == 2 then
          keep = true
          break
        end
        f(i)
        keep = true
      until true
      if not keep then break end
    end
  end
  function Items(list, f)
    for i, v in ipairs(list) do
      local keep = false
      repeat
        if not v then
          keep = true
          break
        end
        f(i, v)
        keep = true
      until true
      if not keep then break end
    end
  end
  function Nested(n, f)
    for i = 1, n do
      local keep = false
      repeat
        if i == 2 then
          keep = true
          break
        end
        for j = 1, 4 do
          if j > i then break end
          f(j)
        end
        keep = true
      until true
      if not keep then break end
    end
  end
  function Early(skip, stop, f)
    for i = 1, 5 do
      local keep = false
      repeat
        if skip(i) then
          keep = true
          break
        end
        if stop(i) then break end
        f(i)
        keep = true
      until true
      if not keep then break end
    end
  end
  function Visible(n, f)
    local keep
    for i = 1, n do
      keep = false
      if i == 1 then keep = true else f(i) end
      if not keep then break end
    end
    return keep
  end
  function Read(n, f)
    for i = 1, n do
      local keep = false
      if i == 2 then
        keep = true
      else
        f(keep)
        keep = true
      end
      if not keep then break end
    end
  end
  function Toggle(f)
    for i = 1, 4 do
      local keep = false
      local function flip() keep = not keep end
      if i == 2 then keep = true else f(i, flip) end
      if not keep then break end
    end
  end
"#,
  exercise: r##"
  local events = ""
  local function log(n)
    assert(#events < 20)
    events = events .. tostring(n)
  end
  local function expect(s)
    assert(events == s, events)
    events = ""
  end
  assert(Count(3, log) == 0)
  expect("321")
  assert(Count(0, log) == 0)
  expect("")
  local function step()
    log(3)
    if #events < 2 then return 0, "" end
    return nil, false
  end
  assert(Again(true, step) == nil)
  expect("33")
  assert(Again(false, step) == false)
  expect("")
  local a, b = All(1, 2, step)
  assert(a == nil and b == false)
  expect("33")
  Start(true, 0, log)
  expect("12")
  Changed(true, log)
  expect("1")
  local function test()
    log(2)
    return #events < 4
  end
  Look(setmetatable({}, {__index = test}), log)
  expect("2122")
  local mt = {__eq = test}
  Test(setmetatable({}, mt), setmetatable({}, mt), log)
  expect("2122")
  Capture(true, function(n, reset) log(n) reset() end)
  expect("1")
  Skip(4, log)
  expect("134")
  Items({"a", false, 0, ""}, log)
  expect("134")
  Nested(3, log)
  expect("1123")
  Early(function(i) return i == 2 end, function(i) return i >= 4 end, log)
  expect("13")
  assert(Visible(0, log) == nil)
  assert(Visible(1, log) == true)
  assert(Visible(3, log) == false)
  expect("2")
  Read(3, log)
  expect("falsefalse")
  Toggle(function(i, flip)
    log(i)
    if i == 1 then flip() end
  end)
  expect("13")
  return events
"##,
  inspect: |source, _| {
    for name in ["Count", "All", "Again", "Start"] {
      let body = function(source, name);
      assert!(
        body.contains("while ") && !body.contains("if ") && !body.contains("break"),
        "{body}"
      );
    }
    for name in ["Look", "Test", "Capture", "Changed"] {
      let body = function(source, name);
      assert!(body.contains("if "), "{body}");
    }
    for name in ["Skip", "Items", "Early"] {
      let body = function(source, name);
      assert!(
        body.contains("for ")
          && !body.contains("repeat")
          && !body.contains(" = true")
          && !body.contains(" = false"),
        "{body}"
      );
      assert_eq!(
        body.matches("break").count(),
        usize::from(name == "Early"),
        "{body}"
      );
    }
    let nested = function(source, "Nested");
    assert!(!nested.contains("repeat"), "{nested}");
    assert_eq!(nested.matches("for ").count(), 2, "{nested}");
    assert_eq!(nested.matches("break").count(), 1, "{nested}");
    assert!(!function(source, "Skip").contains("local "));
    assert!(function(source, "Visible").contains("break"));
    assert!(function(source, "Toggle").contains("break"));
  },
};
