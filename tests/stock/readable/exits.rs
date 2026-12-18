//! A bare return is redundant only when its continuation also exits.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function One(flag, log)
    if flag then log(1) return end
  end
  function Both(a, b, log)
    if a then
      if b then log(2) return end
      return
    end
  end
  function Choice(a, b, log)
    if a then log(1) return end
    if b then log(2) return end
    log(3)
  end
  function Dispatch(check, log, out)
    if check(1) then log(4) out.x = 1 return end
    if check(2) then log(5) log(6) return end
    log(7)
  end
  function Finish(check, log)
    if check(1) then log(4) log(5) return end
    if check(2) then log(6) return end
    log(7)
    log(8)
  end
  function Capture(test, sink)
    if test then
      local value = test()
      sink(function() return value end)
      return
    end
    sink(false)
  end
  function Reject(ok, log)
    if not ok then log(4) return end
    log(5)
    log(6)
  end
  function Busy(check, log)
    if check(1) then log(4) return end
    log(5)
    log(6)
    log(7)
  end
  function Repeated(a, b, log)
    if a then log(1) return end
    if b then log(1) end
  end
  function Skip(x, log)
    if x == 0 then log(0) return
    elseif x == 1 then return
    elseif x == 2 then log(2)
    else log(3) end
  end
  function Effect(test, log)
    if test() then log(7) return end
    log(7)
  end
  function UntilFound(array, log)
    for i = 1, #array do
      if array[i] then log(i) return end
    end
  end
  function Values(x)
    if x then return nil end
    return
  end
  function Last(t, log)
    if t then
      local x = t.x
      if x and log(x) then return end
    end
  end
  function Deferred(ok, run, log)
    if not ok then return end
    run(function() log(1) log(2) log(3) end)
  end
  function Calls(ok, log)
    if not ok then return end
    log(4)
    log(5)
  end
  function Long(a, b, c, d, log)
    if not (a and b) then return end
    if c and d then log(8) end
  end
  function Short(a, b, c, log)
    if not a then return end
    if b and c then log(9) end
  end
"#,
  exercise: r#"
  local output = ""
  local function log(i) output = output .. i return true end
  local function run(fn) fn() end
  One(true, log)
  One(false, log)
  Both(nil, true, log)
  Both(true, true, log)
  Choice(true, true, log)
  Choice(false, 0, log)
  Choice(false, false, log)
  Repeated(1, true, log)
  Repeated(false, true, log)
  for i = 0, 3 do Skip(i, log) end
  Effect(function() log(4) return true end, log)
  Effect(function() log(5) end, log)
  UntilFound({false, true, true}, log)
  assert(select('#', Values(false)) == 0)
  assert(select('#', Values(true)) == 1)
  local t = setmetatable({}, {__index = function() log(8) return 9 end})
  Last(t, log)
  Last({x = false}, log)
  Deferred(nil, run, log)
  Deferred(true, run, log)
  Calls(nil, log)
  Calls(1, log)
  Long(true, false, true, true, log)
  Long(1, 0, "str", true, log)
  Short(true, true, false, log)
  Short(1, 0, true, log)
  assert(output == "121231102347572891234589", output)
  local events = ""
  local function mark(i) events = events .. i end
  local function expect(expected)
    assert(events == expected, events)
    events = ""
  end
  local dispatch = { "14", "1256", "127" }
  local finish = { "145", "126", "1278" }
  for first = 1, 3 do
    local function check(i) mark(i) return i == first end
    local out = {}
    Dispatch(check, mark, out)
    assert(out.x == (first == 1 and 1 or nil))
    expect(dispatch[first])
    Finish(check, mark)
    expect(finish[first])
  end
  local function sink(fn) mark(fn and fn() or 8) end
  Capture(function() return 9 end, sink)
  Capture(false, sink)
  expect("98")
  Busy(function() return false end, mark)
  expect("567")
  Reject(false, mark)
  Reject(true, mark)
  expect("456")
  return output
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in [
    "One", "Both", "Repeated", "Choice", "Effect", "Last", "Short",
  ] {
    let part = body(name);
    assert!(!part.contains("return"), "{part}");
  }
  for name in [
    "Skip",
    "UntilFound",
    "Deferred",
    "Calls",
    "Reject",
    "Busy",
    "Long",
  ] {
    let part = body(name);
    assert!(part.contains("return\n"), "{part}");
  }
  for name in ["Dispatch", "Finish", "Capture"] {
    let part = body(name);
    assert!(
      part.contains("else\n") && !part.contains("return\n"),
      "{part}"
    );
    if name != "Capture" {
      assert!(part.contains("elseif "), "{part}");
    }
  }
  assert_eq!(body("Short").matches(" and ").count(), 2, "{source}");
  let both = body("Both");
  assert!(
    both.contains(" and ") && both.matches("if ").count() == 1,
    "{both}"
  );
  let repeated = body("Repeated");
  assert!(
    repeated.contains(" or ") && repeated.matches("(1)").count() == 1,
    "{repeated}"
  );
  let choice = body("Choice");
  assert!(
    choice.contains("elseif ") && choice.contains("else\n"),
    "{choice}"
  );
  assert_eq!(body("Skip").matches("elseif ").count(), 2, "{source}");
  assert!(body("Values").contains("return nil"), "{source}");
  if !stripped {
    assert!(body("Effect").contains("test()\n  log(7)"), "{source}");
  }
}
