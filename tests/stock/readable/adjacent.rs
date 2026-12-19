//! Repeated tests can share a branch only while their inputs stay stable.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Chain(x, log)
    if x then log(1) end
    if x then log(2) end
    if x then log(3) end
    if not x then log(4) end
  end
  function Both(x, y, log)
    if x and y then log(1) end
    if not x or not y then log(2) end
  end
  function Arms(x, log)
    if x then log(1) else log(2) end
    if x then log(3) else log(4) end
  end
  function Select(x, log)
    if x == nil then log(1) end
    if x ~= nil then log(2) end
  end
  function Writes(x, log)
    if x then x = log(1) end
    if x then log(2) end
  end
  function Captured(x, log)
    local function change() x = nil end
    if x then log(1, change) end
    if not x then log(2) end
  end
  function Meta(x, y, log)
    if x == y then log(1) end
    if x ~= y then log(2) end
  end
  function Read(t, log)
    if t.on then log(1) end
    if t.on then log(2) end
  end
  function Scopes(x, log)
    if x then local a = log(1) log(a) end
    if x then local a = log(2) log(a) end
  end
  function Dispatch(x, log)
    if x == 1 then log(1)
    elseif x == 2 then log(2)
    elseif x == 1 then log(99)
    else log(3) end
  end
  function Choices(x, log)
    if x then log(1)
    elseif x == false then log(2)
    elseif x == nil then log(3)
    else log(99) end
  end
  function Changed(x, log)
    local function change() x = true end
    if x then log(1)
    elseif log(2, change) then log(3)
    elseif x then log(4)
    else log(5) end
  end
"#,
  exercise: r##"
  local events = ""
  local function log(n, change)
    events = events .. n
    if change then change() return false end
    return n
  end
  local function expect(s)
    assert(events == s, events)
    events = ""
  end
  local values = {nil, false, true, 0, "", 1, 2, {}}
  for i = 1, 8 do
    local x = values[i]
    Chain(x, log)
    expect(x and "123" or "4")
    Arms(x, log)
    expect(x and "13" or "24")
    Select(x, log)
    expect(x == nil and "1" or "2")
    Writes(x, function(n) log(n) return nil end)
    expect(x and "1" or "")
    Captured(x, log)
    expect(x and "12" or "2")
    Scopes(x, log)
    expect(x and "1122" or "")
    Dispatch(x, log)
    expect(x == 1 and "1" or x == 2 and "2" or "3")
    Choices(x, log)
    expect(x and "1" or x == false and "2" or "3")
    Changed(x, log)
    expect(x and "1" or "24")
    for j = 1, 8 do
      Both(x, values[j], log)
      expect(x and values[j] and "1" or "2")
    end
  end
  local function alternate()
    log(3)
    return events == "3"
  end
  local mt = {__eq = alternate}
  Meta(setmetatable({}, mt), setmetatable({}, mt), log)
  expect("3132")
  Read(setmetatable({}, {__index = alternate}), log)
  expect("313")
  return events
"##,
  inspect: |source, _| {
    for name in ["Chain", "Arms"] {
      let body = function(source, name);
      assert_eq!(body.matches("if ").count(), 1, "{body}");
      assert!(body.contains("else"), "{body}");
    }
    for name in ["Select", "Both"] {
      let body = function(source, name);
      assert!(body.contains(" and 1 or 2)"), "{body}");
    }
    for name in ["Dispatch", "Choices"] {
      let body = function(source, name);
      assert_eq!(body.matches("elseif ").count(), 1, "{body}");
      assert!(!body.contains("99"), "{body}");
    }
    for name in ["Read", "Meta", "Captured", "Scopes"] {
      let body = function(source, name);
      assert_eq!(body.matches("if ").count(), 2, "{body}");
    }
    assert_eq!(function(source, "Changed").matches("elseif ").count(), 2);
  },
};
