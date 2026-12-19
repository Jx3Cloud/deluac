//! Returning the first match preserves the default, effects and one result.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function First(xs, accept)
    local result
    for i = 1, #xs do
      if accept(xs[i]) then result = i break end
    end
    return result
  end
  function Includes(xs, accept)
    local result = false
    for i = 1, #xs do
      if accept(xs[i]) then result = true break end
    end
    return result
  end
  function FirstOf(xs, accept)
    local found
    for _, value in ipairs(xs) do
      if accept(value) then found = value break end
    end
    return found
  end
  function Find(xs, key)
    local selected
    for i = 1, #xs do
      local entry = xs[i]
      if entry.key == key then selected = entry break end
    end
    return selected
  end
  function Until(n, check)
    local result
    while n > 0 do
      if check(n) then result = n break end
      n = n - 1
    end
    return result
  end
  function Read(n, f)
    local result = false
    for i = 1, n do
      if i == 2 then result = f(i) break end
    end
    return result
  end
  function Priority(xs)
    local rank = 0
    for i = 1, #xs do
      if xs[i] == "a" then rank = 2 break
      elseif xs[i] == "b" then rank = 1 break end
    end
    return rank
  end
  function Nested(n, test)
    local found = false
    for i = 1, n do
      for j = 1, n do
        if test(i, j) then found = true break end
      end
    end
    return found
  end
  function Changed(xs, read)
    local result
    for i = 1, #xs do
      if xs[i] then result = i break end
      result = read(i)
    end
    return result
  end
  function Varargs(n, ...)
    local result = false
    for i = 1, n do
      if i == 2 then result = ... break end
    end
    return result
  end
  function RepeatFind(n, check)
    local found = false
    repeat
      if check(n) then found = n break end
      n = n - 1
    until n == 0
    return found
  end
  function MatchKey(xs, accept)
    local result
    for k, v in next, xs do
      if accept(v) then result = k break end
    end
    return result
  end
  function Cursor(begin, accept)
    local result = false
    for key, value in begin() do
      if accept(key) then result = value break end
    end
    return result
  end
  function Captured(n, save)
    local result = false
    save(function() return result end)
    for i = 1, n do
      if i > 1 then result = i break end
    end
    return result
  end
  function Count(n, log)
    local found = false
    for i = 1, n do
      if i == 2 then found = i break end
      log(found)
    end
    return found
  end
  "#,
  exercise: r#"
  local function one(expected, ...)
    assert(select('#', ...) == 1)
    assert(expected == (...))
  end
  local calls = 0
  local function accept(x)
    calls = calls + 1
    return x == false or x == 2
  end
  one(nil, First({}, accept))
  one(2, First({1, false, 3}, accept))
  one(false, FirstOf({false, 2}, accept))
  one(true, Includes({2, 3}, accept))
  one(false, Includes({1, 3}, accept))
  assert(calls == 6)
  local entry = {key = 4}
  one(entry, Find({{}, entry}, 4))
  one(nil, Find({entry}, 0))
  one(2, Until(3, accept))
  one(nil, Until(1, accept))
  one(2, RepeatFind(4, accept))
  one(false, RepeatFind(1, accept))
  one(1, Priority({"b", "a"}))
  one(2, Priority({"q", "a"}))
  one(0, Priority({}))
  one(false, Read(1, error))
  one(nil, Read(4, function() end))
  one(2, Read(4, function(i) return i, 3 end))
  one(nil, Varargs(2))
  one(false, Varargs(3, false, 4))
  one(false, MatchKey({[false] = 2}, accept))
  one(nil, MatchKey({q = 1}, accept))
  local closed = 0
  local function begin()
    local closer = setmetatable({}, {
      __close = function(_, err)
        assert(err == nil)
        closed = closed + 1
      end,
    })
    local step, state, key = ipairs({3, 0, 1})
    return step, state, key, closer
  end
  one(0, Cursor(begin, accept))
  one(false, Cursor(begin, function() return false end))
  assert(closed == ((_VERSION == "Lua 5.4" or _VERSION == "Lua 5.5") and 2 or 0))
  local read
  one(2, Captured(3, function(f) read = f end))
  assert(read() == 2)
  calls = 0
  one(2, Count(3, function(x) assert(x == false) calls = calls + 1 end))
  assert(calls == 1)
  calls = 0
  one(true, Nested(3, function() calls = calls + 1 return true end))
  assert(calls == 3)
  one(7, Changed({false, false}, function(i) return i + 5 end))
  return calls, closed
  "#,
  inspect: |source, _| {
    for name in [
      "First",
      "Includes",
      "Find",
      "Read",
      "Priority",
      "Varargs",
      "MatchKey",
      "RepeatFind",
    ] {
      let body = function(source, name);
      assert!(!body.contains("break"), "{body}");
    }
    assert!(function(source, "Read").contains("return ("));
    assert!(function(source, "Varargs").contains("return (...)"));
    assert!(function(source, "Priority").contains("return 0"));
    for name in ["Nested", "Changed", "Captured", "Count"] {
      let body = function(source, name);
      assert!(body.contains("break"), "{body}");
    }
  },
};
