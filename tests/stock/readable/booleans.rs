//! A condition observes truth. An operand used as a result can pass
//! through nil, false or the original truthy value.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Field(t, a)
    t.enabled = a and true or false
    return t.enabled
  end
  function Check(a, b)
    return a == b and true or false
  end
  function Values(a, b)
    return a and true, a or false, a or nil, a and b == true or false
  end
  function Positive(a, b)
    return not not a and b == true
  end
  function Inverted(a, b, c)
    return not (not not a or b == c)
  end
  function Converted(a, b, c, row, probe)
    return not not (a and b) and (c or row.y) and probe(3, a)
  end
  function InvertedPair(a, b, c, row, probe)
    return not not (a or b) or c and row.y or probe(4, a)
  end
  function Chained(a, next)
    return a and true and next(), a or nil or next()
  end
  function Calls(check, log)
    if check() and true then log(1) end
    if check() or false then log(2) end
    if check() and true or false then log(3) end
  end
  function Open(...)
    return (...) and true or false
  end
  function Either(a, b)
    return not not (a or b())
  end
  function Both(a, b, c)
    return not not (a and (b or c()))
  end
  function Gate(a, b)
    return not not a and b()
  end
  function Skip(t, value, probe)
    local item = probe(1)
    local n = 1
    local x = t.x
    t.flag = (not value or false) and true
    return ((not value or false) and true) or probe(2)
  end
  function Select(t, value, probe)
    local item = probe(1)
    local n = 1
    local x = t.x
    t.flag = (not not value) and true or false
    return ((not not value) and true or false) and probe(2)
  end
"#,
  exercise: r##"
  local object = {}
  local count, calls = 0, ""
  local function probe(n)
    calls = calls .. (n or "-")
    return "called", 2
  end
  local function check(a, b)
    assert(Field({}, a) == (not not a))
    assert(Check(a, b) == (a == b))
    local yes, no, missing, same = Values(a, b)
    assert(yes == (a and true) and no == (a or false))
    assert(missing == (a or nil) and same == (not not a and b == true))
    assert(Positive(a, b) == same)
    assert(Inverted(a, b, true) == (not a and b ~= true))
    assert(select("#", Open(a, b)) == 1 and Open(a, b) == (not not a))
    calls = ""
    local first, second = Chained(a, probe)
    assert(first == (a and "called") and second == (a or "called"))
    assert(calls == "-")
    calls = ""
    local result = Skip(object, a, probe)
    assert(object.flag == (not a))
    assert(result == (not a or "called") and calls == (a and "12" or "1"))
    calls = ""
    result = Select(object, a, probe)
    assert(object.flag == (not not a))
    assert(result == (a and "called" or false) and calls == (a and "12" or "1"))
  end
  local row = setmetatable({}, {
    __index = function(_, k)
      calls = calls .. k
    end,
  })
  calls = ""
  assert(Converted(false, 0, nil, row, probe) == false and calls == "")
  assert(Converted(true, nil, true, row, probe) == false and calls == "")
  assert(Converted("", 0, nil, row, probe) == nil and calls == "y")
  assert(Converted(1, 0, false, {y = false}, probe) == false and calls == "y")
  assert(Converted(1, 0, "", row, probe) == "called" and calls == "y3")
  assert(select("#", Converted(0, true, true, row, probe)) == 1)
  calls = ""
  assert(InvertedPair(nil, 0, true, row, probe) == true and calls == "")
  assert(InvertedPair(nil, false, 1, row, probe) == "called" and calls == "y4")
  check(nil, true)
  check(false, false)
  check(true, true)
  check(0, true)
  check("", nil)
  check(object, 1)
  calls = ""
  Calls(function()
    count = count + 1
    if count ~= 2 then return 0 end
  end, probe)
  assert(count == 3 and calls == "13")
  local equal = 0
  local mt = {__eq = function() equal = equal + 1 return true end}
  assert(Check(setmetatable({}, mt), setmetatable({}, mt)) and equal == 1)
  assert(Open() == false)
  local function unused() error("short circuit") end
  assert(Either(0, unused) == true and Either("", unused) == true)
  assert(Either(nil, function() return false, true end) == false)
  assert(Both(1, "yes", unused) == true and Both(nil, 1, unused) == false)
  assert(Gate(nil, unused) == false and Gate(false, unused) == false)
  assert(Gate(0, function() return nil end) == nil)
  return calls
"##,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  let (a, b, t, check) = if stripped {
    ("arg1", "arg2", "arg1", "predicate")
  } else {
    ("a", "b", "t", "check")
  };
  let field = body("Field");
  let flag = if stripped { "arg2" } else { "a" };
  assert!(
    field.contains(&format!("{t}.enabled = {flag} and true or false")),
    "{field}"
  );
  let comparison = body("Check");
  assert!(
    comparison.contains(&format!("return {a} == {b}")) && !comparison.contains("and true"),
    "{comparison}"
  );
  let positive = body("Positive");
  assert!(
    positive.contains(&format!("return not not {a} and {b} == true")),
    "{positive}"
  );
  let inverted = body("Inverted");
  assert!(
    inverted.contains(&format!("return not {a} and {b} ~= ")),
    "{inverted}"
  );
  let converted = body("Converted");
  assert!(
    converted.contains(&format!("return not not ({a} and {b}) and "))
      && !converted.contains("goto"),
    "{converted}"
  );
  let calls = body("Calls");
  assert_eq!(
    calls.matches(&format!("if {check}() then")).count(),
    3,
    "{calls}"
  );
  let chained = body("Chained");
  assert!(
    !chained.contains("and true") && !chained.contains("or nil"),
    "{chained}"
  );
  assert!(body("Open").contains("return ... and true or false"));
  for name in ["Either", "Both"] {
    let part = body(name);
    assert!(!part.contains("not not "), "{part}");
    assert!(
      part.contains(" and true or false")
        || (part.contains("return true") && part.contains("return false")),
      "{part}"
    );
  }
}
