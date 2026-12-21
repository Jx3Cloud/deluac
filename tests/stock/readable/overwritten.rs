//! A store is disposable only if all paths kill it before an observation.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Reset(x, flag, emit)
    x = 42
    if flag then x = 4 else x = 7 end
    emit(x)
    return x
  end
  function Written(emit)
    local n = 1
    emit(n)
    n = 42
    n = 3
    emit(n)
    return n
  end
  function Across(flag, emit)
    local n = 1
    emit(n)
    n = 42
    if flag then n = 4 else n = 7 end
    emit(n)
    return n
  end
  function InArm(x, flag, emit)
    if flag then x = 42 end
    x = 2
    emit(x)
    return x
  end
  function Exit(x, flag)
    x = 42
    if flag then return 3 end
    x = 7
    return x
  end
  function Read(x, flag)
    x = 42
    if flag then return x end
    x = 7
    return x
  end
  function Conditional(x, flag)
    x = 42
    if flag then x = 7 end
    return x
  end
  function Look(x, t)
    x = t.key
    x = 2
    return x
  end
  function Captured(x, emit)
    local function read() return x end
    x = 42
    emit(read)
    x = 7
    return read
  end
  function Skip(x, steps)
    x = 42
    for i = 1, steps do x = 7 end
    return x
  end
  function Test(x, ready)
    if ready() then x = 42 end
    x = 3
    return x
  end
  function Choice(choose, row, send)
    local flag = choose()
    local text = "unused"
    if flag then text = row.first else text = row.second end
    send(text)
    return text
  end
  function Partial(choose, row)
    local text = "keep"
    if choose() then text = row.first end
    return text
  end
  function Observed(choose, row)
    local text = "before"
    if choose(function() return text end) then
      text = row.first
    else
      text = row.second
    end
    return text
  end
  "#,
  exercise: r#"
  local calls = {}
  local function emit(x) calls[#calls + 1] = x end
  assert(Written(emit) == 3)
  for _, flag in ipairs({false, true}) do
    local expected = flag and 4 or 7
    assert(Reset(nil, flag, emit) == expected)
    assert(Across(flag, emit) == expected)
    assert(InArm(nil, flag, emit) == 2)
    assert(Exit(nil, flag) == (flag and 3 or 7))
    assert(Read(nil, flag) == (flag and 42 or 7))
    assert(Conditional(nil, flag) == (flag and 7 or 42))
    assert(Test(nil, function() emit(9) return flag end) == 3)
  end
  assert(Skip(nil, 0) == 42 and Skip(nil, 3) == 7)
  local read = Captured(nil, function(f) emit(f()) end)
  assert(read() == 7)
  local t = setmetatable({}, {__index = function() emit(5) end})
  assert(Look(nil, t) == 2)
  local trace = table.concat(calls, ",")
  assert(trace == "1,3,7,1,7,2,9,4,1,4,2,9,42,5")
  local function yes() return true end
  local function no() return false end
  local values = {first = false, second = "second"}
  assert(Choice(yes, values, emit) == false)
  assert(Choice(no, values, emit) == "second")
  assert(Partial(no, values) == "keep")
  local function inspect(get)
    assert(get() == "before")
    return true
  end
  assert(Observed(inspect, values) == false)
  return trace
  "#,
  inspect: |source, _| {
    for name in ["Reset", "Written", "Across", "InArm", "Exit", "Test"] {
      let body = function(source, name);
      assert!(!body.contains("42"), "{body}");
    }
    for name in ["Read", "Conditional", "Skip", "Captured"] {
      let body = function(source, name);
      assert!(body.contains("42"), "{body}");
    }
    assert!(function(source, "Look").contains(".key"));
    assert!(!function(source, "InArm").contains("if "));
    assert!(
      !function(source, "Choice").contains("\"unused\""),
      "{source}"
    );
    assert!(function(source, "Partial").contains("\"keep\""), "{source}");
    assert!(
      function(source, "Observed").contains("\"before\""),
      "{source}"
    );
  },
};
