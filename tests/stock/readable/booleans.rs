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
    assert(missing == (a or nil) and same == ((a and b) == true))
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
  return calls
"##,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  let (a, b, t, check) = if stripped {
    ("arg1", "arg2", "arg1", "arg1")
  } else {
    ("a", "b", "t", "check")
  };
  let field = body("Field");
  let flag = if stripped { "arg2" } else { "a" };
  assert!(
    field.contains(&format!("{t}.enabled = not not {flag}")),
    "{field}"
  );
  let comparison = body("Check");
  assert!(
    comparison.contains(&format!("return {a} == {b}")) && !comparison.contains("and true"),
    "{comparison}"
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
  assert!(body("Open").contains("return not not ..."));
}
