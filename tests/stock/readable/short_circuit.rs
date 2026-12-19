//! Reuse a short-circuit operand only when the chosen Lua value survives.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Choose(a, b, c)
    return a and b or a and c
  end
  function Suffix(a, b, c)
    if a and c or b and c then return 1 end
    return 0
  end
  function Repeated(x, y)
    return x and y or y, (x or y) and (x or y)
  end
  function Kept(a, b, c)
    return a and b and a, a or b or a, a and c or b and c
  end
  function Unique(x)
    return x == 1 or x == 2 or x == 1
  end
  function Branch(a, b, use)
    if a == nil then return end
    if b == nil then return end
    if a == nil then return end
    return use(a, b)
  end
  function Lookup(t, b, c)
    return t.key and b or t.key and c
  end
  function Mutated(a, c)
    local function change() a = nil; return false end
    return a and change() or a and c
  end
  function Fallback(a, b, c)
    return a or b and a or c
  end
  function Allowed(x)
    return (x == 1 or x == 2) and x ~= 3
  end
  function Calls(k, h)
    return k and h(1) or k and h(2)
  end
  function Sequence(k, h)
    if k and h(1) or k and h(2) and h(3) then return 1 end
    return 0
  end
  function Always(t, send)
    local kind = t.read()
    if not kind or kind == "" or kind ~= 1 or kind ~= 2 or kind ~= 3 then
      t.send(kind)
    end
    return send(kind,kind,kind,kind)
  end
  function SelectTarget(target, config, lookup, use)
    target = target or config.default or not config.disabled and lookup(config) or {}
    use(target)
    return target
  end
  function Dynamic(x, y, z)
    return x == y and z or x == y and "seen"
  end
"#,
  exercise: r##"
  local values = {false, true, 0, "", {}, 2}
  for i = 0, #values do
    local a = values[i]
    assert(Allowed(a) == (a == 1 or a == 2))
    assert(Unique(a) == (a == 1 or a == 2))
    for j = 0, #values do
      local b = values[j]
      local first, second = Repeated(a, b)
      assert(first == b and second == (a or b))
      for k = 0, #values do
        local c = values[k]
        assert(Choose(a, b, c) == (a and (b or c)))
        assert(Suffix(a, b, c) == ((a or b) and c and 1 or 0))
        assert(Fallback(a, b, c) == (a or c))
      end
    end
  end
  local x, y, z = Kept(2, 3, 4)
  assert(x == 2 and y == 2 and z == 4)
  x, y, z = Kept(false, nil, false)
  assert(x == false and y == false and z == nil)
  assert(select(3, Kept(true, nil, false)) == nil)
  assert(Branch(nil, 1, error) == nil and Branch(2, nil, error) == nil)
  assert(Branch(2, 1, function(a, b) return a + b end) == 3)
  local log = ""
  local function step(i)
    log = log .. i
    if i == 1 then return false end
    return i, 4
  end
  assert(Calls(nil, step) == nil and Sequence(false, step) == 0 and log == "")
  assert(select("#", Calls(true, step)) == 1 and log == "12")
  assert(Sequence(0, step) == 1 and log == "12123")
  local calls = 0
  local ops = {
    read = function() calls = calls + 1 return 2 end,
    send = function(v) calls = calls + v end,
  }
  assert(Always(ops, function(v) return v end) == 2 and calls == 3)
  local compared = 0
  local mt = {__eq = function() compared = compared + 1 return compared == 2 end}
  assert(Dynamic(setmetatable({}, mt), setmetatable({}, mt), false) == "seen")
  assert(compared == 2)
  local n = 0
  local t = setmetatable({}, {__index = function() n = n + 1 return n == 1 end})
  assert(Lookup(t, false, 9) == false and n == 2)
  local events, seen = "", nil
  local function lookup(config)
    events = events .. "L"
    return config.value, "extra"
  end
  local function use(value)
    events = events .. "U"
    seen = value
  end
  local config = setmetatable({value=0}, {
    __index = function(_, k)
      events = events .. k
      return false
    end,
  })
  assert(SelectTarget("", config, lookup, use) == "" and events == "U")
  events = ""
  assert(SelectTarget(false, config, lookup, use) == 0 and seen == 0)
  assert(events == "defaultdisabledLU")
  config.disabled, events = true, ""
  local empty = SelectTarget(nil, config, lookup, use)
  assert(events == "defaultU" and type(empty) == "table" and seen == empty)
  config.disabled, config.value, events = false, false, ""
  local fallback = SelectTarget(nil, config, lookup, use)
  assert(events == "defaultLU" and seen == fallback and fallback ~= empty)
  config.default, events = 7, ""
  assert(SelectTarget(nil, config, lookup, use) == 7 and events == "U")
  assert(Mutated(true, 9) == nil)
  return n
"##,
  inspect: |source, _| {
    let choose = function(source, "Choose");
    assert!(
      choose.contains(" and (") && choose.matches(" and ").count() == 1,
      "{choose}"
    );
    let suffix = function(source, "Suffix");
    assert!(
      suffix.contains(") and ") && suffix.matches(" or ").count() == 2,
      "{suffix}"
    );
    let repeated = function(source, "Repeated");
    assert!(
      !repeated.contains(" and ") && repeated.matches(" or ").count() == 1,
      "{repeated}"
    );
    assert_eq!(
      function(source, "Unique").matches("== 1").count(),
      1,
      "{source}"
    );
    assert_eq!(
      function(source, "Branch").matches("== nil").count(),
      2,
      "{source}"
    );
    assert_eq!(
      function(source, "Lookup").matches(".key").count(),
      2,
      "{source}"
    );
    assert!(!function(source, "Allowed").contains("~= 3"), "{source}");
    assert!(!function(source, "Always").contains("if "), "{source}");
    for name in ["Calls", "Sequence"] {
      let body = function(source, name);
      assert!(
        body.contains(" and (") && body.contains("(1) or "),
        "{body}"
      );
    }
    let target = function(source, "SelectTarget");
    assert!(
      !target.contains("if ") && target.contains(".default or not ") && target.contains(" or {}"),
      "{target}"
    );
    let fallback = function(source, "Fallback");
    assert!(
      !fallback.contains(" and ") && fallback.matches(" or ").count() == 1,
      "{fallback}"
    );
  },
};
