//! A return can reuse a saved result without repeating its producer.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Twice(x)
    local y = x
    return y, y
  end
  function Chain(x)
    local y = x
    local z = y
    return y, z
  end
  function Shared(x)
    local y = x
    local z = x
    return y or z
  end
  function One(x)
    local y = x
    if y then return x end
    return y
  end
  function Once(fetch)
    local x = fetch()
    local y = x
    local z = y
    return y, z
  end
  function Field(row)
    local x = row.next
    local y = x
    return y, y
  end
  function Unstable(x, change)
    local y = x
    change(function(next) x = next end)
    return x, y
  end
  function Observe(x, f)
    local y = x
    x = f()
    return y, x
  end
  function InOrder(x, y)
    local first = x
    x = y
    return first, x, first
  end
  function FirstValue(f)
    local x = f()
    local y = x
    return x, y, nil
  end
  function Saved(x, y, flag)
    local value = x
    if flag then value = y end
    return value, x
  end
  function Existing(x, y)
    x = y
    return x, x
  end
  function Updated(x, y, f)
    local c = x
    f(c)
    c = y
    return c, c
  end
  function Repeat(x, y)
    x = y
    return x or y
  end
  function Rearrange(x, y)
    x, y = y, x
    return x, y
  end
  "#,
  exercise: r#"
  local calls = 0
  local function fetch()
    calls = calls + 1
    return 17, "extra"
  end
  local function pair(expected, ...)
    assert(select('#', ...) == 2)
    local a, b = ...
    assert(a == expected and b == expected)
  end
  local function check(x)
    pair(x, Twice(x))
    pair(x, Chain(x))
    pair(x, Existing(8, x))
    assert(One(x) == x and Shared(x) == x and Repeat(8, x) == x)
    local a, b, c = InOrder(x, 7)
    assert(a == x and b == 7 and c == x)
    a, b = Unstable(x, function(change) change(7) end)
    assert(a == 7 and b == x)
    a, b = Saved(x, 7, true)
    assert(a == 7 and b == x)
    a, b = Rearrange(x, 7)
    assert(a == 7 and b == x)
  end
  check(nil)
  check(false)
  check(0)
  check("")
  check({})
  pair(17, Once(fetch))
  pair(17, Field(setmetatable({}, {__index = fetch})))
  local function triple(...)
    assert(select('#', ...) == 3)
    local x, y, z = ...
    assert(x == 17 and y == 17 and z == nil)
  end
  triple(FirstValue(fetch))
  local a, b = Observe(4, fetch)
  assert(a == 4 and b == 17)
  pair(7, Updated(4, 7, fetch))
  assert(calls == 5)
  return calls
  "#,
  inspect: |source, _| {
    for name in [
      "Twice",
      "Chain",
      "Shared",
      "One",
      "Existing",
      "Repeat",
      "Rearrange",
    ] {
      let body = function(source, name);
      assert!(!body.contains(" = ") && !body.contains("if "), "{body}");
    }
    for name in ["Once", "FirstValue", "Field"] {
      let body = function(source, name);
      assert_eq!(body.matches("local ").count(), 1, "{body}");
    }
    assert_eq!(function(source, "Field").matches(".next").count(), 1);
  },
};
