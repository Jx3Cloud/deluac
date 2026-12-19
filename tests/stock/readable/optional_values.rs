//! An absent result is nil even when the condition itself was false.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Limit(enabled, use)
    local amount
    if enabled then amount = 0 end
    use(amount)
    return amount
  end
  function Label(state, use)
    local name
    if state == "ready" then name = "" else name = nil end
    use(name)
    return name
  end
  function Score(enabled, count, use)
    local value
    if enabled then value = count or 0 end
    use(value)
    return value
  end
  function Present(key, use)
    local seen
    if key ~= nil then seen = true end
    use(seen)
    return seen
  end
  function Prefix(match, name)
    if match(name) then return name or "default" end
    return nil
  end
  function Pick(flag, value, use)
    local chosen
    if flag then chosen = value end
    use(chosen)
    return chosen
  end
  function Disabled(flag)
    if flag then return false end
    return nil
  end
  function Skip(enabled, get)
    if enabled then return get() end
    return nil
  end
  function Previous(enabled, value, use)
    local chosen = value
    if enabled then chosen = 0 end
    use(chosen)
    return chosen
  end
  "#,
  exercise: r##"
  local last, calls, tests = 0, 0, 0
  local function use(...)
    assert(select("#", ...) == 1)
    last = ...
    calls = calls + 1
  end
  assert(Limit(false, use) == nil and last == nil)
  assert(Limit(nil, use) == nil and last == nil)
  assert(Limit(0, use) == 0 and last == 0)
  assert(Label("ready", use) == "" and last == "")
  assert(Label(false, use) == nil and last == nil)
  assert(Score(false, 4, use) == nil and last == nil)
  assert(Score("", false, use) == 0 and last == 0)
  assert(Score(true, 5, use) == 5 and last == 5)
  assert(Present(false, use) == true and last == true)
  assert(Present(nil, use) == nil and last == nil)
  local function match(value)
    tests = tests + 1
    return value ~= nil
  end
  assert(Prefix(match, false) == "default" and Prefix(match, nil) == nil)
  assert(Prefix(match, "") == "" and tests == 3)
  assert(Pick(true, false, use) == false and last == false)
  assert(Pick(false, false, use) == nil and last == nil)
  assert(Disabled(true) == false and Disabled(false) == nil)
  local function get() return false, nil, 2 end
  assert(select("#", Skip(false, get)) == 1 and select("#", Skip(true, get)) == 3)
  assert(Previous(false, false, use) == false and last == false)
  assert(Previous(true, false, use) == 0 and last == 0)
  assert(calls == 14)
  return tostring(calls) .. "/" .. tostring(tests)
  "##,
  inspect: |source, _| {
    for (name, selected) in [
      ("Limit", " and 0 or nil"),
      ("Label", r#" and "" or nil"#),
      ("Score", " or 0) or nil"),
      ("Present", " ~= nil or nil"),
      ("Prefix", r#" or "default") or nil"#),
    ] {
      let part = function(source, name);
      assert!(part.contains(selected) && !part.contains("if "), "{part}");
    }
    for name in ["Pick", "Disabled", "Skip", "Previous"] {
      let part = function(source, name);
      assert!(part.contains("if "), "{part}");
    }
  },
};
