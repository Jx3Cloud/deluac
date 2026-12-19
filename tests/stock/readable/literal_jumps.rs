//! A Lua 5.1.2 jump must not bypass a newly introduced conversion.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Available(flag, src)
    local answer
    if flag or src.ready then answer = true else answer = nil end
    return answer
  end
  function Truth(a, b)
    local value = a or b
    return value and true or nil
  end
  function Default(a, b, ...)
    local value = (a or b) and 0
    return not not value or ...
  end
  function Falsy(a, b, v)
    local value = a and b
    return (value or false) and v
  end
  function Side(a, f)
    local value = (a and f()) or 0
    return not not value or nil
  end
  function Disabled(x, y, fallback)
    local a = (x or y) and nil
    return not a or fallback
  end
  function Nested(x, y, flag)
    local a = x and ((y and flag) or 1)
    return not a and x
  end
  function Inverted(x, y, flag, src)
    local a = (x or src.value) and ((y and flag) or 1)
    a = not a
    return not not a and x
  end
  function Observed(enabled, f, fallback)
    local a = (enabled and f()) or 0
    return not a and fallback
  end
  function Standalone(a, b)
    return (a or b) and true
  end
  function Selected(x, y, flag, ...)
    return flag and (x and y or not flag or true) or ...
  end
  function Fallback(x, y, flag, ...)
    return flag and (x and y or flag and true) or ...
  end
  function Opposite(x, y, flag, ...)
    return flag or (x or y) and not flag and false and ...
  end
  function Invert(x, y, z)
    return not ((x and y or nil) and true) or z
  end
  function Convert(x, y, z)
    return not not ((x and y or nil) and true) and z
  end
  function ZeroTail(x, y, z)
    return not (((x or y) and 0) or false) and z
  end
  function Stopped(x, y, flag, f)
    return not (flag or (((x or y) and nil) or nil and false) and f(y))
  end
  function Evaluated(x, fetch, flag, fallback)
    return flag and (x and fetch() or not flag or true) or fallback
  end
  "#,
  exercise: r##"
  local reads, calls = 0, 0
  local src = setmetatable({}, {
    __index = function()
      reads = reads + 1
      return "ready"
    end
  })
  assert(Available(37, src) == true and reads == 0)
  assert(Available(false, src) == true and reads == 1)
  assert(Available(nil, {}) == nil)
  assert(Truth(37, false) == true and Truth(nil, "") == true)
  assert(Truth(false, nil) == nil and Truth(nil, false) == nil)
  assert(Default(37, false, 9) == true and Default(nil, 0, 9) == true)
  assert(Default(nil, false, 9) == 9 and select("#", Default(false, nil, 9, 10)) == 1)
  assert(Falsy(nil, 1, 7) == false and Falsy(true, false, 7) == false)
  assert(Falsy(1, 0, nil) == nil and Falsy(0, "", 7) == 7)
  local function effect()
    calls = calls + 1
    return nil
  end
  assert(Side(false, effect) == true and calls == 0)
  assert(Side(true, effect) == true and calls == 1)
  assert(Disabled(0, false, "fallback") == true)
  assert(Disabled(false, nil, 7) == true)
  assert(Nested(0, nil, true) == false)
  assert(Nested(nil, true, false) == nil)
  assert(Inverted(3, nil, true, src) == false and reads == 1)
  assert(Inverted(false, 1, false, src) == false and reads == 2)
  assert(Observed(false, effect, 8) == false and calls == 1)
  assert(Observed(true, effect, 9) == false and calls == 2)
  assert(Standalone(37, false) == true)
  assert(Standalone(false, nil) == nil and Standalone(nil, false) == false)
  -- An earlier jump must not return the input to a skipped test.
  local function one(expected, ...)
    assert(select("#", ...) == 1 and (...) == expected)
  end
  for _, choose in ipairs({Selected, Fallback}) do
    one(true, choose(nil, 1, true, 9))
    one(true, choose(false, "ok", 1, 9))
    one(0, choose(true, 0, true, 9))
    one(true, choose(1, false, true, 9))
    one(false, choose(2, 3, nil, false, "extra"))
  end
  one(false, Opposite(0, nil, false, 9))
  one(nil, Opposite(false, nil, false, 9))
  one(true, Invert(nil, true, 8))
  one(8, Invert(0, "", 8))
  one(false, Convert(false, true, 7))
  one(7, Convert("a", 0, 7))
  one(false, ZeroTail(1, false, 2))
  one(2, ZeroTail(nil, false, 2))
  one(true, Stopped(false, false, nil, error))
  one(false, Stopped(1, 2, true, error))
  one(true, Evaluated(false, error, true, 3))
  one(true, Evaluated(true, effect, true, 3))
  one(3, Evaluated(true, error, false, 3))
  assert(calls == 3)
  return tostring(reads) .. "/" .. tostring(calls)
  "##,
  inspect: |source, _| {
    let available = function(source, "Available");
    assert!(
      available.contains("not not (") && available.contains(" or nil"),
      "{available}"
    );
    assert_eq!(available.matches(".ready").count(), 1, "{available}");
    let standalone = function(source, "Standalone");
    assert!(
      standalone.contains(" and true") && !standalone.contains("not not"),
      "{standalone}"
    );
  },
};
