//! Check the difference between truth tests and observable short-circuit values.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Check(x, log)
    if x ~= nil and x then log("t") end
    if x ~= nil and x ~= false then log("a") end
    if x == nil or x == false then log("f") end
    if x ~= nil and x == false then log("b") end
  end
  function Defaults(x, other)
    return x ~= nil and x or other, x ~= nil and x, x == nil or x
  end
  function Flags(x)
    return x == nil or x == false, x ~= nil and x ~= false, x ~= nil and x == false
  end
  function Unreachable(x, fail)
    return x or (x and fail()), x and (x or fail())
  end
  function Ready(a, b, fail)
    return a and b and (b or fail()), a or b or (b and fail())
  end
  function FirstTruthy(a, b, fail)
    return a and b and (a or fail())
  end
  function AfterLookup(row, key, field)
    if not row then return end
    local item = row[key]
    if not row then return end
    return item[field]
  end
  function AfterCall(active, probe, emit)
    if not active then return end
    probe(1)
    if active then emit(2) end
  end
  function AfterCapture(active, run)
    if not active then return end
    run(function() active = false end)
    if active then error("stale truth") end
  end
  function Reassigned(active, read)
    if not active then return end
    active = read()
    if active then error("stale assignment") end
  end
  function CheckAgain(a, b, probe)
    if not a then return end
    return probe(), a or probe(), b and a
  end
  function Use(active, item, fallback)
    return active and item ~= nil and (item == nil or fallback)
  end
  function Both(a, b)
    return not not a and not not b, not not a or not not b
  end
  function Known(a, b, c, hit)
    if a and b and (a or hit()) and c then return hit() end
  end
  function Maybe(active, change, other)
    return active and change(function() active = false end) and (active or other())
  end
  function Tested(a, b, c, probe, obj)
    return not (probe(a) and b and (b or c) and nil and obj.y)
  end
  function Never(a, b, c, fail)
    return not (a and (b or c) and nil and (fail(3) or fail(4)))
  end
  function Available(missing, item)
    return not (missing or item.kind ~= "dir")
  end
  function Strict(a, b)
    return not (not a or b), not (a and not b)
  end
  function Ordered(a, b)
    return not (a == nil or a < b)
  end
  function Nested(a, b)
    return not (not not a and not b), not (not not a and not not b)
  end
  function BooleanLocal(a, b)
    local result = not not (a and b)
    return result
  end
  function Captured(x)
    return function(y)
      return x ~= nil and x or y
    end
  end
  function Compare(a, b)
    return a == b and a == b, a < b and a < b
  end
  function Lookup(t)
    return t.x ~= nil and t.x or "default"
  end
  function Read(next_value, log)
    local value
    while true do
      value = next_value()
      if value == nil then break end
      log(value)
    end
  end
"#,
  exercise: r#"
  local events = ""
  local function log(v) events = events .. tostring(v) end
  local function check(x, expected)
    local v, exact, first = Defaults(x, "default")
    assert(v == (x or "default") and exact == (x ~= nil and x) and first == (x == nil or x))
    local missing, present, off = Flags(x)
    assert(missing == not x and present == (not not x) and off == (x == false))
    local one, two = Unreachable(x, error)
    assert(one == x and two == x and Captured(x)("other") == (x or "other"))
    events = ""
    Check(x, log)
    assert(events == expected)
  end
  check(nil, "f")
  check(false, "fb")
  check(true, "ta")
  check(0, "ta")
  check("", "ta")
  check({}, "ta")
  local function check_both(a, b)
    assert(FirstTruthy(a, b, error) == (a and b and a))
    local left, right = Ready(a, b, error)
    assert(left == (a and b) and right == (a or b))
    left, right = Both(a, b)
    assert(left == not not (a and b) and right == not not (a or b))
    assert(Use(a, b, 8) == (a and b ~= nil and 8))
    local calls = 0
    local function probe(x) calls = calls + 1 return x end
    assert(Tested(a, b, 3, probe, nil) == true and calls == 1)
    assert(Never(a, b, 3, error) == true)
    local function hit() calls = calls + 1 return 9 end
    if a and b then
      assert(Known(a, b, true, hit) == 9 and calls == 2)
    else
      assert(Known(a, b, true, hit) == nil and calls == 1)
    end
  end
  check_both(nil, false)
  check_both(false, nil)
  check_both("", nil)
  check_both(0, false)
  check_both("", 0)
  check_both(true, {})
  check_both("first", "second")
  local t = { child = { value = 42 } }
  assert(AfterLookup(t, "child", "value") == 42)
  assert(AfterLookup(nil, "child", "value") == nil)
  local order = ""
  local function add(x) order = order .. x end
  AfterCall(true, add, add)
  AfterCall(false, error, error)
  assert(order == "12")
  AfterCapture(true, function(f) f() end)
  Reassigned(true, function() return nil end)
  local calls = 0
  local x, y, z = CheckAgain("first", false, function() calls = calls + 1 return nil end)
  assert(x == nil and y == "first" and z == false and calls == 1)
  local function change(f) f() return true end
  assert(Maybe(true, change, function() return 4 end) == 4)
  assert(Available(true, nil) == false)
  assert(Available(false, {kind = "dir"}) == true)
  assert(Available(false, {kind = "file"}) == false)
  local left, right = Strict(0, "")
  assert(left == false and right == true)
  left, right = Strict(nil, 0)
  assert(left == false and right == true)
  assert(Ordered(0/0, 0) == true)
  assert(Ordered(nil, nil) == false)
  left, right = Nested(0, false)
  assert(left == false and right == true)
  left, right = Nested("", {})
  assert(left == true and right == false)
  assert(BooleanLocal(nil, true) == false and BooleanLocal({}, 0) == true)
  local eq, lt = 0, 0
  local mt = {
    __eq = function() eq = eq + 1 return eq == 1 end,
    __lt = function() lt = lt + 1 return lt == 1 end,
    __le = error
  }
  local first, second = Compare(setmetatable({}, mt), setmetatable({}, mt))
  assert(first == false and second == false and eq == 2 and lt == 2)
  assert(Ordered(setmetatable({}, mt), setmetatable({}, mt)) == true)
  assert(lt == 3)
  local reads = 0
  local object = setmetatable({}, { __index = function()
    reads = reads + 1
    return reads
  end })
  assert(Lookup(object) == 2 and reads == 2)
  local i = 0
  events = ""
  Read(function()
    i = i + 1
    if i == 1 then return false end
    if i == 2 then return 0 end
  end, log)
  assert(events == "false0" and i == 3)
  return events
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  let (x, other) = if stripped {
    ("arg1", "arg2")
  } else {
    ("x", "other")
  };
  let check = body("Check");
  let log = if stripped { "callback" } else { "log" };
  assert_eq!(check.matches(&format!("if {x} then")).count(), 1, "{check}");
  assert!(
    check.contains(&format!(
      "if {x} then\n    {log}(\"t\")\n    {log}(\"a\")\n  else\n    {log}(\"f\")\n  end"
    )),
    "{check}"
  );
  assert!(check.contains(&format!("if {x} == false then")), "{check}");
  let defaults = body("Defaults");
  assert!(
    defaults.contains(&format!(
      "return {x} or {other}, {x} ~= nil and {x}, {x} == nil or {x}"
    )),
    "{defaults}"
  );
  let flags = body("Flags");
  assert!(
    flags.contains(&format!(
      "return not {x}, {x} and true or false, {x} == false"
    )),
    "{flags}"
  );
  assert!(body("Unreachable").contains(&format!("return {x}, {x}")));
  assert!(!body("Captured").contains("~= nil"));
  let (a, b, c) = if stripped {
    ("arg1", "arg2", "arg3")
  } else {
    ("a", "b", "c")
  };
  assert!(body("Ready").contains(&format!("return {a} and {b}, {a} or {b}")));
  assert!(body("FirstTruthy").contains(&format!("return {a} and {b} and {a}")));
  for name in ["AfterLookup", "AfterCall"] {
    let code = body(name);
    assert_eq!(code.matches("if ").count(), 1, "{code}");
  }
  for name in ["AfterCapture", "Reassigned"] {
    let code = body(name);
    assert_eq!(code.matches("if ").count(), 2, "{code}");
  }
  let probe = if stripped { c } else { "probe" };
  let again = body("CheckAgain");
  assert!(
    again.contains(&format!("return {probe}(), {a}, {b} and {a}")),
    "{again}"
  );
  let both = body("Both");
  assert!(
    both.contains(&format!("return ({a} and {b}) and true or false, ")),
    "{both}"
  );
  assert!(
    both.contains(&format!("not not ({a} or {b})"))
      || both.contains(&format!("({a} or {b}) and true or false")),
    "{both}"
  );
  assert!(body("Known").contains(&format!("if {a} and {b} and {c} then")));
  assert!(body("Never").contains("return true"));
  assert!(body("Tested").contains(&format!("({a}) and {b} and nil")));
  let (active, item, fallback) = if stripped {
    (a, b, c)
  } else {
    ("active", "item", "fallback")
  };
  assert!(body("Use").contains(&format!("return {active} and {item} ~= nil and {fallback}")));
  assert!(body("Maybe").contains(&format!("and ({active} or ")));
  let available = body("Available");
  assert!(
    available.contains("return not ") && available.contains(r#".kind == "dir""#),
    "{available}"
  );
  assert_eq!(body("Compare").matches(" == ").count(), 2);
  assert_eq!(body("Lookup").matches(".x").count(), 2);
  assert!(!body("Read").contains("not ("), "{source}");
}
