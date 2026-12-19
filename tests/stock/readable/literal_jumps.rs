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
  function Standalone(a, b)
    return (a or b) and true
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
  assert(Standalone(37, false) == true)
  assert(Standalone(false, nil) == nil and Standalone(nil, false) == false)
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
