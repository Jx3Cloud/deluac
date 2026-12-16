//! Literal comparisons can identify a branch without replacing its numeric result.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Kind(x)
    return x == "utf16" or x == "utf16"
  end
  function Ends(x)
    return x ~= nil and x == "end"
  end
  function Guard(x, emit)
    if x and x == "yes" then emit(x) end
    if x and x == 1 then emit(x) end
    if x ~= false and x == 1 then emit(x) end
  end
  function False(x)
    return x and x == "yes"
  end
  function Number(x)
    return x ~= nil and x == 1
  end
  function Contradict(x)
    return x == "ok" and "ok" ~= x, x ~= "ok" or x == "ok"
  end
  function Both(x)
    return x == "one" or x == "two", x == 1 or x == 1.0
  end
  function Same(x)
    if x == "foo" then return "foo" end
    return x
  end
  function SameNum(x)
    if x == 0 then return 0 end
    return x
  end
  function Lookups(obj)
    return obj.value == "a" or obj.value == "a"
  end
  function NilReturn(x)
    if x then return x == "a" end
    return false
  end
  function Match(x)
    if x == "a" then return true end
    return x == "a"
  end
  function Backwards(x)
    if "ok" ~= x then return x end
    return "ok"
  end
  function Constant(x)
    return x == 1 or x == 1
  end
  function Numeric(x)
    if x == 1 then return 1 end
    return x
  end
  function Separate(a, b)
    return a == 1 or b == 1
  end
  function Captured(x)
    return function()
      return x ~= nil and x == "end"
    end
  end
  function LookupSame(obj)
    if obj.kind == "a" then return "a" end
    return obj.kind
  end
  function Lost(x)
    return x or x == "a"
  end
  function Embedded(x)
    if x == "ok\000a" then return "ok\000b" end
    return x
  end
"#,
  exercise: r#"
  local calls = 0
  local function emit(x)
    assert(x == "yes" or x == 1)
    calls = calls + 1
  end
  local function check(x)
    assert(Kind(x) == (x == "utf16") and Ends(x) == (x == "end"))
    Guard(x, emit)
    assert(False(x) == (x and x == "yes"))
    assert(Number(x) == (x == 1) and Constant(x) == (x == 1))
    local f, t = Contradict(x)
    assert(f == false and t == true)
    local text, number = Both(x)
    assert(text == (x == "one" or x == "two") and number == (x == 1))
    assert(Same(x) == x and Backwards(x) == x)
    assert(SameNum(x) == x and Numeric(x) == x)
    assert(NilReturn(x) == (x == "a") and Match(x) == (x == "a"))
    assert(Captured(x)() == (x == "end"))
    assert(Lost(x) == (x or x == "a"))
  end
  check(nil)
  check(false)
  check(true)
  check("yes")
  check("utf16")
  check("end")
  check("foo")
  check("a")
  check("ok")
  check("one")
  check("two")
  check(1)
  check("1")
  check(0)
  check(-0.0)
  check("")
  check(setmetatable({}, {__eq = error}))
  assert(calls == 3 and 1 / SameNum(-0.0) > 0)
  if math.type then assert(math.type(Numeric(1.0)) == "integer") end
  assert(Separate(2, 1) and not Separate(2, 3))
  assert(Embedded("ok\000a") == "ok\000b")
  local nan = 0 / 0
  assert(not Constant(nan) and not Number(nan) and SameNum(nan) ~= SameNum(nan))
  local reads = 0
  local object = setmetatable({}, {__index = function()
    reads = reads + 1
    if reads == 1 then return "b" end
    return "a"
  end})
  assert(Lookups(object) and reads == 2)
  reads = 0
  assert(LookupSame(object) == "a" and reads == 2)
  return tostring(calls + reads)
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  let x = if stripped { "arg1" } else { "x" };
  for name in ["Kind", "Ends", "Number", "NilReturn", "Match", "Constant"] {
    let part = body(name);
    assert_eq!(part.matches(" == ").count(), 1, "{part}");
    assert!(
      !part.contains(" and ") && !part.contains(" or ") && !part.contains("if "),
      "{part}"
    );
  }
  for name in ["Same", "Backwards"] {
    let part = body(name);
    assert!(
      part.contains(&format!("return {x}")) && !part.contains("==") && !part.contains("~="),
      "{part}"
    );
  }
  assert!(body("Contradict").contains("return false, true"));
  assert!(!body("Guard").contains(" and "));
  assert!(body("False").contains(" and "));
  assert_eq!(body("Lookups").matches(".value").count(), 2);
  assert_eq!(body("LookupSame").matches(".kind").count(), 2);
  assert_eq!(body("Separate").matches(" == ").count(), 2);
}
