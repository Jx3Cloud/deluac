//! A conditional may be redundant even when the local's exact value matters.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Known(x, f)
    local number, text = 0, ""
    f(number, text)
    if number then f(x) end
    if text == "" then f(text) end
    return number, text
  end
  function Options(opts, emit)
    opts = opts or {}
    emit(opts)
    if opts and opts.normalize then emit(opts.normalize) end
    return opts
  end
  function Field(t, k)
    local opts = t.options or {}
    return opts and opts[k]
  end
  function Single(x, f)
    local a = x or 1
    f(a)
    return a and f(x)
  end
  function First(x, f, ...)
    local a = x or 1
    f(a)
    return a and ...
  end
  function Guard(x, f)
    if not x then return nil end
    f(x)
    return x or f(2)
  end
  function InPlace(f, use)
    local ok = true
    ok = ok and f()
    use(ok)
    return ok
  end
  function Alias(x, f)
    local a = x
    f(a)
    if x then
      f(1)
      if a then f(2) end
    end
    return a
  end
  function Pair(x, f)
    local a = x
    f(a)
    if x == nil and a == nil then return f(x) end
    return a
  end
  function Positive(x, flag, f)
    local a = f(x)
    if flag then a = 0 f(1) else a = "" f(2) end
    if a then f(3) end
    return a
  end
  function Negative(x, flag, f)
    local a = f(x)
    if flag then a = nil f(1) else a = false f(2) end
    if a then f(3) end
    return a
  end
  function Either(x, y, f)
    local a = f(x)
    if x then a = y f(1) else a = y f(2) end
    if a then
      f(3)
      if y then f(4) end
    end
    return a
  end
  function Mixed(x, flag, f)
    local a = true
    f(a)
    if flag then a = false f(x) end
    if a then f(2) end
    return a
  end
  function Reused(x, y, flag, f)
    if flag then
      local a = false
      f(a)
    else
      local b = false
      f(b)
    end
    local c = x
    f(c)
    if c then f(y) end
    return c
  end
  function Mutate(x, replace)
    local a = x
    if x then
      replace(function() a = nil end)
      if a then return true end
    end
    return false
  end
  function Loop(x, f)
    local a = false
    f(a)
    for i = 1, 3 do
      if a then f(i) end
      a = x
    end
    if a then f(4) end
    return a
  end
  function Both(t, f)
    local a = t.value
    f(a)
    if a and t.value then f(2) end
    return a
  end
"#,
  exercise: r##"
  local count = 0
  local function log(x) count = count + 1 return x end
  local number, text = Known(1, log)
  assert(number == 0 and text == "" and count == 3)
  local function many(x) return x, 2, 3 end
  assert(select("#", Single(nil, many)) == 1 and Single(nil, many) == nil)
  assert(select("#", First(nil, log, nil, 2)) == 1)
  assert(First(1, log, 7, 8) == 7)
  assert(select("#", First(nil, log)) == 1)
  assert(not InPlace(function() return false, true end, log))
  count = 0
  local opts = setmetatable({}, {__index = function() return log(true) end})
  assert(Options(opts, log) == opts and count == 4)
  assert(type(Options(nil, log)) == "table" and count == 5)
  assert(Field({options = opts}, "first") and count == 6)
  assert(Field({}, "first") == nil and count == 6)
  assert(Guard(opts, log) == opts and count == 7)
  assert(Guard(nil, log) == nil and count == 7)
  local values = {false, true, 0, "", 1, "x", {}, {}}
  for i = 0, #values do
    local x, y = values[i], values[i + 1]
    count = 0
    assert(Alias(x, log) == x and count == (x and 3 or 1))
    count = 0
    assert(Pair(x, log) == x and count == (x == nil and 2 or 1))
    count = 0
    assert(Positive(x, x, log) == (x and 0 or "") and count == 3)
    count = 0
    local v = Negative(x, x, log)
    if x then assert(v == nil) else assert(v == false) end
    assert(count == 2)
    count = 0
    assert(Either(x, y, log) == y and count == (y and 4 or 2))
    count = 0
    assert(Mixed(y, x, log) == (not x) and count == 2)
    count = 0
    assert(Reused(x, y, x, log) == x and count == (x and 3 or 2))
    assert(not Mutate(x, function(change) change() end))
    assert(Mutate(x, function() end) == (not not x))
    count = 0
    assert(Loop(x, log) == x and count == (x and 4 or 1))
    count = 0
    local t = setmetatable({}, {__index = function() return log(x) end})
    assert(Both(t, log) == x and count == (x and 4 or 2))
  end
  return count
"##,
  inspect: |source, _| {
    let tests = |name| function(source, name).matches("if ").count();
    assert_eq!(tests("Known"), 0, "{}", function(source, "Known"));
    for name in ["Alias", "Pair", "Positive", "Negative"] {
      let body = function(source, name);
      assert_eq!(tests(name), 1, "{body}");
    }
    assert_eq!(tests("Either"), 2);
    for name in ["Options", "Field", "Single", "First"] {
      let body = function(source, name);
      assert!(!body.contains(" and "), "{body}");
    }
    assert!(function(source, "Single").contains("return ("));
    assert!(function(source, "First").contains("return (...)"));
    assert!(!function(source, "Guard").contains(" or "));
    assert_eq!(function(source, "InPlace").matches(" = ").count(), 1);
    assert!(!function(source, "Pair").contains(" and "));
    assert_eq!(function(source, "Both").matches(".value").count(), 2);
  },
};
