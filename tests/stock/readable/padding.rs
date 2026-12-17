//! Keep value counts observable to assignments, iterators and their callers.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Loops(step, state, obj, ...)
    for k in step, state(), nil do emit(k) end
    for k in step, obj:state(), nil do emit(k) end
    for k in step, ..., nil do emit(k) end
    for k in step, nil, false do emit(k) end
    for k in step, state() do emit(k) end
  end
  function Assign(a, b, c, f, ...)
    a, b, c = f(), nil, nil
    emit(a, b, c)
    a, b, c = ..., nil, nil
    emit(a, b, c)
    a, b, c = nil, nil, nil
    emit(a, b, c)
    a, b, c = f(), nil
    emit(a, b, c)
    a, b, c = ..., nil
    emit(a, b, c)
    a, b, c = nil, nil
    emit(a, b, c)
    return f(), nil, nil
  end
"#,
  exercise: r##"
  local seen, closed = "", 0
  local handle = setmetatable({}, { __close = function() closed = closed + 1 end })
  local function step(state, control)
    seen = seen .. tostring(state) .. "/" .. tostring(control) .. ","
  end
  local function state() return 1, 2, handle end
  Loops(step, state, {state = state}, 3, 4, handle)
  assert(seen == "1/nil,1/nil,3/nil,nil/false,1/2,")
  if _VERSION == "Lua 5.4" or _VERSION == "Lua 5.5" then
    assert(closed == 1)
  end
  local count = 0
  function emit(...)
    assert(select("#", ...) == 3)
    local a, b, c = ...
    count = count + 1
    assert(b == nil and c == nil)
    if count == 1 or count == 4 then assert(a == 1) end
    if count == 2 or count == 5 then assert(a == 3) end
    if count == 3 or count == 6 then assert(a == nil) end
  end
  assert(select("#", Assign(4, 5, 6, state, 3, 4)) == 3)
  assert(count == 6)
  return seen
"##,
  inspect,
};

fn inspect(source: &str, _: bool) {
  let loops = function(source, "Loops");
  assert!(!loops.contains(", nil do"), "{loops}");
  assert_eq!(loops.matches(", (").count(), 3, "{loops}");
  assert!(loops.contains(", (...) do"), "{loops}");
  assert!(loops.contains(", nil, false do"), "{loops}");
  let assignments = function(source, "Assign");
  // A full assignment can store the last nil directly. Only the
  // three shorter lists already use a temporary for that value.
  assert_eq!(assignments.matches(" = (").count(), 2, "{assignments}");
  assert!(assignments.contains(" = nil\n"), "{assignments}");
  assert_eq!(
    assignments.matches(", nil, nil").count(),
    4,
    "{assignments}"
  );
}
