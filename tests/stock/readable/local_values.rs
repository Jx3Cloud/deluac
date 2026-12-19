//! Track values across copies, calls and joins without losing observable writes.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Reset(f)
    local a = 4
    f(a)
    a = 4
    f(a)
    return a
  end
  function Copy(x, f)
    local a = x
    local b = a
    f(a, b)
    b = x
    f(a, b)
    return a, b
  end
  function Through(x, y, flag, f)
    local a = x
    if flag then f(a) else f(y) end
    a = x
    f(a)
    return a
  end
  function Either(x, y, flag, f)
    local a = x
    if flag then x = y return a end
    a = x
    f(a)
    return a
  end
  function Joined(x, y, flag, f)
    local a = x
    f(a)
    if flag then x = y f(x) end
    a = x
    f(a)
    return a
  end
  function Same(x, f)
    local a = x
    f(a)
    a = a or x
    f(a)
    return a
  end
  function Paired(x, y, f)
    local a, b = x, y
    f(a, b)
    a, b = x, y
    f(a, b)
    return a, b
  end
  function Swapped(x, y, f)
    local a, b = x, y
    f(a, b)
    a, b = b, a
    f(a, b)
    return a, b
  end
  function SameNil(x, f)
    local a = x
    if x == nil then a = nil end
    f(a)
    return a
  end
  function SameFalse(x, f)
    if x == false then x = false end
    f(x)
    return x
  end
  function SameString(x, f)
    if x == "done" then x = "done" end
    f(x)
    return x
  end
  function Number(x, f)
    if x == 1 then x = 1 end
    if x == 0 then x = 0 end
    f(x)
    return x
  end
  function Captured(x, f)
    local a = x
    f(a)
    f(function(value) x = value end)
    a = x
    f(a)
    return a
  end
  function Overwritten(x, f)
    local a = x
    f(function(value) a = value end)
    a = x
    return a
  end
  function Read(t, f)
    local a = t.key
    f(a)
    a = t.key
    f(a)
    return a
  end
  function Loop(x, y, f)
    local a = x
    for i = 1, 2 do
      f(a)
      a = x
      x = y
    end
    return a
  end
"#,
  exercise: r#"
  local count = 0
  local function log() count = count + 1 end
  assert(Reset(log) == 4 and count == 2)
  local items = {false, true, 0, 1, "", "done", {}, {}}
  for i = 0, #items do
    local x, y = items[i], items[i + 1]
    local a, b = Copy(x, log)
    assert(a == x and b == x and Same(x, log) == x)
    a, b = Paired(x, y, log)
    assert(a == x and b == y)
    a, b = Swapped(x, y, log)
    assert(a == y and b == x)
    assert(SameNil(x, log) == x and SameFalse(x, log) == x)
    assert(SameString(x, log) == x)
    assert(Through(x, y, true, log) == x and Through(x, y, false, log) == x)
    assert(Either(x, y, true, error) == x and Either(x, y, false, log) == x)
    assert(Joined(x, y, true, log) == y and Joined(x, y, false, log) == x)
    local function change(fn)
      if type(fn) == "function" then fn(y) end
    end
    assert(Captured(x, change) == y and Overwritten(x, change) == x)
    assert(Loop(x, y, log) == y)
  end
  local reads = 0
  local t = setmetatable({}, {__index = function()
    reads = reads + 1
    return reads
  end})
  assert(Read(t, log) == 2 and reads == 2)
  assert(1 / Number(-1 / math.huge, log) > 0)
  if math.type then assert(math.type(Number(1.0, log)) == "integer") end
  return count
"#,
  inspect: |source, _| {
    // Stripped declarations can split into individual initializers.
    let updates = |name| {
      function(source, name)
        .lines()
        .filter(|line| line.contains(" = ") && !line.trim_start().starts_with("local "))
        .count()
    };
    // Either returns the saved value on one path. That path's
    // assignment to the parameter cannot affect the result.
    for name in ["Reset", "Copy", "Through", "Same", "Paired", "Either"] {
      assert_eq!(updates(name), 0, "{}", function(source, name));
    }
    assert_eq!(updates("Swapped"), 1, "{}", function(source, "Swapped"));
    for name in ["SameNil", "SameFalse", "SameString"] {
      let body = function(source, name);
      assert!(!body.contains("if "), "{body}");
    }
    assert_eq!(function(source, "Read").matches(".key").count(), 2);
    assert_eq!(updates("Number"), 2);
  },
};
