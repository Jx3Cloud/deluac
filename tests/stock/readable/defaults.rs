//! Keep lazy updates to a captured binding separate from updates to observable fields.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  local user, pending, active
  function Cached(init)
    if not user then user = init() end
    return user
  end
  function Replace(init)
    if user then user = init(user) end
    return user
  end
  function Fresh(name)
    if not pending then pending = {} end
    pending[name] = true
    return pending
  end
  function Bound(x, y, save)
    save(function() return x end)
    if not x then x = y end
    return x
  end
  function Step(x, change, save)
    save(function() return x end)
    if x then x = change(x) end
    return x
  end
  function NilOnly(init)
    if user == nil then user = init() end
    return user
  end
  function Explicit(init)
    if user == false then user = init() end
    return user
  end
  function Field(obj, init)
    if not obj.name then obj.name = init() end
    return obj.name
  end
  function Global(init)
    if not external then external = init() end
    return external
  end
  function Nested(flag, init)
    if flag then
      if not active then active = init() end
    end
    return active
  end
  function Both(x, y, init)
    if x and not y then y = init() end
    return y
  end
  function OnDemand(init, emit, save)
    local x
    save(function() return x end)
    for i = 1, 3 do
      if not x then x = init(i) end
      emit(x)
    end
  end
  function Override(init)
    if not user then
      user = init(function(value) user = value end)
    end
    return user
  end
  function SetUser(x)
    user = x
  end
  function Shadow(x, init, save)
    if not x then
      local x = init()
      save(function() return x end)
    end
    return x
  end
"#,
  exercise: r#"
  local log = ""
  local function emit(x) log = log .. tostring(x) end
  local function bad() error("unexpected callback") end
  local function none() end
  local function many() return 0,1,2 end
  local function count(...) return select('#',...) end
  assert(count(Cached(none)) == 1)
  assert(Cached(many) == 0 and Cached(bad) == 0)
  assert(Replace(function(x) return x == 1 end) == false)
  assert(Replace(bad) == false)
  assert(NilOnly(bad) == false)
  assert(Explicit(many) == 0)
  local a = Fresh("a")
  assert(Fresh("b") == a and a.a and a.b)
  local read
  local function save(f) read = f end
  assert(Bound(false,7,save) == 7 and read() == 7)
  assert(Bound(0, false,save) == 0 and read() == 0)
  assert(Step(false,bad,save) == false and read() == false)
  assert(Step(true,none,save) == nil and read() == nil)
  local proxy = setmetatable({}, {__index=function() emit("r") return true end,
    __newindex=bad})
  assert(Field(proxy,bad) and log == "rr")
  external = 1
  assert(Global(bad) == 1)
  assert(Nested(false,bad) == nil and Nested(true,many) == 0)
  assert(Both(false,false,bad) == false and Both(true,false,many) == 0)
  local function init(i)
    emit(i)
    if i == 2 then return 7 end
    return false
  end
  OnDemand(init,emit,save)
  assert(read() == 7 and log == "rr1false277")
  SetUser(nil)
  assert(Override(function(change) change(3) return 4 end) == 4 and Cached(bad) == 4)
  assert(Shadow(false,many,save) == false and read() == 0)
  return log
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in ["Cached", "Replace", "Fresh", "Bound", "Step", "OnDemand"] {
    let part = body(name);
    assert!(!part.contains("if "), "{part}");
  }
  for name in ["NilOnly", "Explicit", "Field", "Global", "Both", "Shadow"] {
    let part = body(name);
    assert!(part.contains("if "), "{part}");
  }
  assert!(body("Fresh").contains(" or {}"));
  if !stripped {
    for line in [
      "user = user or init()",
      "user = user and init(user)",
      "x = x or y",
      "x = x and change(x)",
      "x = x or init(i)",
    ] {
      assert!(source.contains(line), "missing {line}\n{source}");
    }
  }
}
