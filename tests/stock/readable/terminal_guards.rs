//! A guard may consume a scalar result once, on every path into the test.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Check(lookup, key)
    local valid = lookup(key)
    if not valid then return nil, "missing" end
    return true
  end
  function Defined(lookup, key)
    local value = lookup(key)
    if value == nil then return false, key end
    return true
  end
  function Method(t, key)
    local present = t:has(key)
    if not present then return false, key end
    return true
  end
  function Field(t, key)
    local present = t[key]
    if present then return true, key end
    return false
  end
  function Forward(lookup, key, ...)
    local present = lookup(key)
    if present then return ... end
    return false
  end
  function Measure(rows, stats, limit, begin)
    begin()
    if rows:open() and limit > stats:total() then
      local size = rows:size()
      local delta = stats:total() - stats.old:total()
      return size, delta
    end
  end
  function ReadAgain(lookup, key)
    local value = lookup(key)
    if value then return value, key end
    return false
  end
  function Required(lookup, key, ready)
    local valid = lookup(key)
    if ready and valid then return true, key end
    return false
  end
  "#,
  exercise: r##"
  local calls = 0
  local function lookup(key)
    calls = calls + 1
    return key, "spare"
  end
  local obj = setmetatable({
    has = function(_, key) return lookup(key) end
  }, {
    __index = function(_, key) return lookup(key) end
  })
  local value, reason = Check(lookup, false)
  assert(value == nil and reason == "missing")
  assert(Check(lookup, 0) == true)
  assert(Defined(lookup, false) == true)
  assert(Defined(lookup, nil) == false)
  assert(Method(obj, false) == false)
  assert(Method(obj, "") == true)
  assert(Field(obj, false) == false)
  value, reason = Field(obj, 0)
  assert(value == true and reason == 0)
  assert(select("#", Forward(lookup, true, 1, nil, 3)) == 3)
  assert(select("#", Forward(lookup, true)) == 0)
  assert(Forward(lookup, nil, 3) == false)
  value, reason = ReadAgain(lookup, obj)
  assert(value == obj and reason == obj)
  assert(Required(lookup, true, false) == false)
  assert(calls == 13)
  local steps = {}
  local function step(name)
    steps[#steps + 1] = name
  end
  local rows = {
    open = function() step("open") return true end,
    size = function() step("size") return 50 end
  }
  local stats = {
    total = function() step("total") return 17 end,
    old = { total = function() step("old") return 12 end }
  }
  local size, delta = Measure(rows, stats, 20, function() step("begin") end)
  assert(size == 50 and delta == 5)
  assert(table.concat(steps, ",") == "begin,open,total,size,total,old")
  return tostring(calls)
  "##,
  inspect: |source, _| {
    for name in ["Check", "Defined", "Method", "Field", "Forward"] {
      let part = function(source, name);
      assert!(part.contains("if ") && !part.contains("local "), "{part}");
    }
    // A method's SELF instruction supplies the receiver. Its slot
    // is free for the second local after the test.
    let measure = function(source, "Measure");
    let (setup, body) = measure.split_once("if ").unwrap();
    assert!(
      !setup.contains("local ") && body.contains(":open()"),
      "{measure}"
    );
    for name in ["ReadAgain", "Required"] {
      let part = function(source, name);
      assert!(part.contains("local "), "{part}");
    }
  },
};
