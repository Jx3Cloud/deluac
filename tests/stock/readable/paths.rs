//! Reuse only facts known on the edge leading to a statement.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function RepeatTest(x, fail)
    if x == "a" then return "good" end
    if x == "a" then return fail() end
    return "unknown"
  end
  function Positive(x)
    if not x then return nil end
    return x and x.y
  end
  function Falsy(x)
    if x then return true end
    return x and x.y
  end
  function Checked(x, call)
    if not x then return nil, "missing" end
    return x and call(x)
  end
  function NoRepeat(x, call)
    if x == nil then return 1 end
    if x ~= nil and call(x) then return 2 end
    return 3
  end
  function Choose(x, call)
    if x then
      return x and call(x)
    else
      return x or 42
    end
  end
  function Confirm(x)
    if x ~= nil then return x ~= nil and x.value end
    return nil
  end
  function NotSame(x,y,call)
    if x then return x or call(y) end
    return x and call(y)
  end
  function Sequence(x, emit)
    if x then
      if x then emit("a") end
      emit("b")
    end
  end
  function Intervene(x, change)
    if not x then return nil end
    change(function(v) x=v end)
    return x and x.value
  end
  function Multiple(x, change)
    if not x then return nil end
    return change(function(v) x=v end), x and x.value
  end
  function Impure(x, change)
    if not x then return nil end
    return change(function(v) x=v end) and x and x.value
  end
  function NilDistinction(x)
    if x == nil then return "missing" end
    return x and x.value
  end
  function Truth(x)
    if not x then return x and 2 end
    return x and 1
  end
  function Closed(x, change)
    if not x then return nil end
    local active = function() return x end
    change(function(value) x = value end)
    return active() and x.value
  end
  function Compound(x, y)
    if not y or not x then return nil, "missing" end
    return x and x.value
  end
  function Invalidated(x, change)
    if not x or not change(function(v) x = v end) then return nil end
    return x and x.value
  end
  function Duplicate(x, emit)
    if x == "a" then emit(1)
    elseif x == "a" then emit(2)
    elseif x ~= "a" then emit(3)
    else emit(4) end
  end
  function Loop(x, next_value)
    if not x then return end
    local n = 0
    while x do
      n = n + 1
      if n >= 2 then break end
      x = next_value()
    end
    return n
  end
  function GuardNested(x, y, log)
    if x then
      if x and y then log("a") end
    end
  end
  function LostFalse(x, change)
    if x ~= nil then change() end
    return x and change(x)
  end
  function Step(x)
    if not x then return nil, "missing" end
    if x and x.ready then return "ok" end
    return "later"
  end
  function Paired(x, y, check)
    if x == "left" then return "l" end
    if y == "left" then return check() end
    return "r"
  end
  function Asserted(x)
    if x then return not x, "error" end
    return true, "ok"
  end
  function Remainder(x,...)
    if not x then return nil, "missing" end
    return x and ...
  end
  function Skip(x, y, call)
    if y and x then return x and call(x) end
    return "no"
  end
  function Observe(x, log)
    if not x then return end
    local name = x and x.name
    log(name)
    return name
  end
  function Missing(x, effect)
    if x == nil then return "none" end
    if x == nil then effect() end
    return x
  end
  function Lookup(t)
    if t.enabled then return t.enabled end
    return false
  end
  function Compare(a,b)
    if a == b then return a == b end
    return false
  end
"#,
  exercise: r#"
  local function nope() error("unreachable") end
  local function many(x) return x, false, nil end
  local function one(expected, ...)
    assert(select('#', ...) == 1 and expected == (...))
  end
  local function empty() end
  local point = {y=2, value=7, ready=true, name="R"}
  assert(RepeatTest("a", nope) == "good" and RepeatTest("b", nope) == "unknown")
  assert(Positive(nil) == nil and Positive(point) == 2)
  assert(Falsy(false) == false and Falsy(nil) == nil and Falsy(0) == true)
  one(point, Checked(point, many))
  one(nil, Checked(true, empty))
  local first,second = Checked(nil, nope)
  assert(first == nil and second == "missing")
  assert(NoRepeat(nil,nope) == 1 and NoRepeat(point, many) == 2 and NoRepeat(false,many) == 3)
  one("ok", Choose("ok", many))
  assert(Choose(false, nope) == 42)
  assert(Confirm(point) == 7 and Confirm(nil) == nil)
  assert(NotSame(false, 1, nope) == false and NotSame(0, 1, nope) == 0)
  local log = ""
  local function emit(v) log = log .. tostring(v) end
  Sequence(point, emit)
  Sequence(false, nope)
  assert(log == "ab")
  local function change(update) update(false) return true end
  local a,b = Multiple(point,change)
  assert(a and b == false)
  assert(Intervene(point, change) == false and Impure(point, change) == false)
  assert(NilDistinction(false) == false and NilDistinction(nil) == "missing")
  assert(Truth(false) == false and Truth(nil) == nil and Truth(0) == 1)
  assert(Closed(point, change) == false)
  assert(Compound(point, true) == 7 and Compound(nil, true) == nil)
  assert(Invalidated(point, change) == false)
  Duplicate("a",emit)
  Duplicate("b",emit)
  assert(log == "ab13")
  assert(Loop(7, empty) == 1)
  GuardNested(true, 0, emit)
  assert(LostFalse(nil, nope) == nil)
  assert(Step(point) == "ok" and Step({}) == "later")
  assert(Paired("x", "left", function() return "yes" end) == "yes")
  assert(Asserted(0) == false and Asserted(nil) == true)
  one(2, Remainder(true, 2, 3))
  one(nil, Remainder(true))
  one(point, Skip(point, true, many))
  assert(Observe(point, emit) == "R" and log == "ab13aR")
  assert(Missing(false, nope) == false and Missing(nil, nope) == "none")
  local count = 0
  local function once() count = count + 1 return count == 1 end
  assert(Lookup(setmetatable({}, {__index=once})) == false and count == 2)
  count = 0
  local mt = {__eq=once}
  assert(Compare(setmetatable({},mt), setmetatable({},mt)) == false and count == 2)
  return log
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in ["Positive", "Checked", "Confirm", "Compound", "Observe"] {
    let part = body(name);
    assert!(!part.contains(" and "), "{part}");
  }
  assert_eq!(body("RepeatTest").matches(" == ").count(), 1);
  assert!(!body("Duplicate").contains("elseif"));
  assert_eq!(body("Duplicate").matches(" == ").count(), 1);
  assert!(body("Checked").contains("return ("));
  assert!(body("Remainder").contains("return (...)"));
  assert!(body("Asserted").contains("return false,"));
  assert!(body("NilDistinction").contains(" and "));
  assert_eq!(body("Lookup").matches(".enabled").count(), 2);
  assert_eq!(body("Compare").matches(" == ").count(), 2);
  if !stripped {
    for line in [
      "return x.y",
      "return (call(x))",
      "local name = x.name",
      "return x.ready and \"ok\" or \"later\"",
    ] {
      assert!(source.contains(line), "missing {line}\n{source}");
    }
  }
}
