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
  assert_eq!(check.matches(&format!("if {x} then")).count(), 2, "{check}");
  assert!(check.contains(&format!("if not {x} then")), "{check}");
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
    flags.contains(&format!("return not {x}, not not {x}, {x} == false")),
    "{flags}"
  );
  assert!(body("Unreachable").contains(&format!("return {x}, {x}")));
  assert!(!body("Captured").contains("~= nil"));
  let available = body("Available");
  assert!(
    available.contains("return not ") && available.contains(r#".kind == "dir""#),
    "{available}"
  );
  assert_eq!(body("Compare").matches(" == ").count(), 2);
  assert_eq!(body("Lookup").matches(".x").count(), 2);
  assert!(!body("Read").contains("not ("), "{source}");
}
