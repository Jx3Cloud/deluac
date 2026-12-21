//! Scalar choices must preserve false, nil, exact numeric types and arity.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Literal(flag, f)
    local value
    if flag then value = 1 else value = 0 end
    f(value)
    return value
  end
  function Code(flag)
    if check(4, flag) then return "" else return "no" end
  end
  function SelectCapture(flag)
    local label
    if check(5, flag) then label = "yes" else label = "no" end
    return function() return label end
  end
  function Assigned(flag, value, f)
    local result
    if flag then result = value else result = "default" end
    f(result)
    return result
  end
  function Kind(flag)
    if flag then return 1 else return 1.0 end
  end
  function AssignedFlag(flag)
    local value
    if flag then value = false else value = nil end
    return value, 1
  end
  function Chosen(x, y, f)
    local value
    if x then value = not not y else value = false end
    f(value)
    return value
  end
  function IdentityTest(x)
    return x == true or x, x ~= false and x, x ~= nil and x
  end
  function AssignedIdentity(x, f)
    local y
    if x == false then y = false else y = x end
    f(y)
    return y
  end
  function LocalStore(x, probe)
    local value
    if check(6, x) then value = 7 else value = 7 end
    probe(value)
    return value
  end
  function SameStore(x)
    local value
    if check(6, x) then value = 7 else value = 7 end
    probe(value)
    return value
  end
  function Indicator(a, b)
    if a then return "a" elseif b then return "b" else return "c" end
  end
  function Dynamic(flag)
    if flag then return 0 end
    return produce()
  end
"#,
  exercise: r##"
  local log = ""
  function probe(n) log = log .. tostring(n) end
  function check(i, value) probe(i) return value end
  function produce() return nil, 1, nil end
  assert(Literal(0, probe) == 1 and Literal(false, probe) == 0)
  assert(Code(true) == "" and Code(nil) == "no")
  assert(SelectCapture(0)() == "yes" and SelectCapture(nil)() == "no")
  assert(log == "104455", log)
  assert(Kind(false) == 1 and Kind(0) == 1)
  if math.type then
    assert(math.type(Kind(false)) == "float")
    assert(math.type(Kind(0)) == "integer")
  end
  assert(Assigned(true, nil, probe) == nil)
  assert(Assigned(0, false, probe) == false)
  assert(Assigned(false, 2, probe) == "default")
  assert(AssignedFlag(false) == nil and AssignedFlag(0) == false)
  assert(select("#", AssignedFlag(false)) == 2)
  assert(Chosen(nil, true, probe) == false and Chosen(0, 0, probe) == true)
  assert(Chosen("yes", nil, probe) == false)
  local function verify(value)
    local a, b, c = IdentityTest(value)
    assert(a == value and b == value and c == (value ~= nil and value))
    assert(AssignedIdentity(value, probe) == value)
  end
  verify(nil)
  verify(false)
  verify(0)
  verify(true)
  log = ""
  assert(LocalStore(false, probe) == 7 and log == "67", log)
  log = ""
  assert(SameStore(false) == 7 and SameStore(0) == 7 and log == "6767", log)
  assert(Indicator(0, true) == "a" and Indicator(nil, 0) == "b" and Indicator(false, false) == "c")
  assert(select("#", Dynamic(0)) == 1 and select("#", Dynamic(false)) == 3)
  return log
"##,
  inspect,
};

fn inspect(source: &str, _stripped: bool) {
  for name in ["Literal", "Code", "SelectCapture"] {
    let body = function(source, name);
    assert!(
      body.contains(" and ") && body.contains(" or ") && !body.contains("if "),
      "{body}"
    );
  }
  let capture = function(source, "SelectCapture");
  assert!(
    capture
      .lines()
      .any(|l| l.trim().starts_with("local ") && l.contains(" = check(")),
    "{capture}"
  );
  for name in ["Assigned", "AssignedFlag", "Dynamic"] {
    let body = function(source, name);
    assert!(body.contains("if ") && !body.contains(" or "), "{body}");
  }
  let chosen = function(source, "Chosen");
  assert_eq!(chosen.matches("and true or false").count(), 1, "{chosen}");
  assert!(!chosen.contains("if "), "{chosen}");
  let identity = function(source, "IdentityTest");
  assert!(
    !identity.contains("true") && !identity.contains("false") && identity.contains("~= nil"),
    "{identity}"
  );
  assert!(
    !function(source, "AssignedIdentity").contains("false"),
    "{source}"
  );
  // Looking up the global probe can run __index before the call
  // reuses the temporary. A direct parameter needs no such lookup.
  for (name, effect) in [
    ("LocalStore", "\n  check(6, "),
    ("SameStore", "do local _ = check(6, "),
  ] {
    let store = function(source, name);
    assert!(
      store.contains(effect) && !store.contains("if ") && store.matches(" = 7").count() == 1,
      "{store}"
    );
  }
  assert!(
    function(source, "Indicator").contains("elseif "),
    "{source}"
  );
}
