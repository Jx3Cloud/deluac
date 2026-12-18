//! Forward a local's last write only where Lua still returns exactly one value.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function ResolveAt(read, src, resolve, key)
    read()
    local path = src.path
    local result = resolve(key, path)
    if result then return result end
    return path
  end
  function Fallback(read, src, key)
    read()
    local path = src.x or src.y
    if path == nil then return key end
    return 1
  end
  function SelectAnd(read, src)
    read()
    local seen = src.x
    if not seen then return seen end
    return 1
  end
  function SelectOr(read, src)
    read()
    local seen = src.x
    if seen then return seen end
    return "empty"
  end
  function SelectTruthy(read, src)
    read()
    local seen = src.x
    if not not seen then return seen end
    return true
  end
  function Forward(read, src, call, key)
    local result = call(read(key), src.value)
    return result, key
  end
  function Short(read, src, key)
    local result = src[read(key)]()
    return result, key
  end
  function Small(read)
    local n = read()
    return n < 5
  end
  function Below(read, index)
    local n = read(index)
    return n < 5
  end
  function Sized(read)
    local list = read()
    return #list >= 1
  end
  function Pair(read, ...)
    local x = read()
    return x, ...
  end
  function Reuse(read)
    local x = read()
    return x, x.key
  end
  function Rank(row)
    local a = row.read(row.first)
    local b = row.read(row.last)
    return a < b and -1 or a > b and 1 or 0
  end
  function RankAfterRelease(row, create, observe)
    local item = create()
    observe(item)
    item = nil
    observe()
    local a = row.read(row.first)
    local b = row.read(row.last)
    return a < b and -1 or a > b and 1 or 0
  end
  function Pick(row, save)
    local a = row.read(row.first)
    local b = row.read(row.last)
    local chosen
    save(function() return chosen end)
    chosen = a and b or a
    return chosen
  end
  function Expose(factory)
    local output = factory:open("demo")
    function output:get() return output.value end
    local published = output
    return published
  end
  function ExposeCall(open)
    local output = open("demo")
    function output:get() return output.value end
    local published = output
    return published
  end
  function CapturedCopy(factory, save)
    local output = factory:open("demo")
    function output:get() return output.value end
    local published = output
    save(function() return published end)
    return published
  end
  function Unchanged(value)
    local function change()
      value = 4
      return 3
    end
    local old = value
    return old == change()
  end
  function Apply(x, action)
    if x then x = action(x) end
    return x
  end
  function Read(input, fallback)
    local result = input()
    return result or fallback
  end
  function Scalar(x, action)
    x = action(x)
    return x
  end
  function First(x, ...)
    x = ...
    return x
  end
  function Branch(flag, input, fallback)
    if flag then
      local x = input()
      return x or fallback
    end
    return 7
  end
  function Default(flag, a, b)
    local result = a
    if flag then result = b end
    return result
  end
  function Saved(x, action, save)
    save(function() return x end)
    x = action(x)
    return x
  end
  function Snapshot(a, b)
    local function change() a = b return false end
    local choice = a
    if change() then choice = 1 end
    return choice
  end
  function Twice(probe)
    local x = probe()
    return x and x.field
  end
  function ProbeFirst(x, probe, test)
    x = probe()
    return test() and x
  end
"#,
  exercise: r#"
  local function read(key) return key, "unused" end
  local function resolve(key, path)
    assert(path == "base")
    return key, "unused"
  end
  for _, key in ipairs({ false, 0, "file" }) do
    local result, extra = ResolveAt(read, {path="base"}, resolve, key)
    assert(result == (key or "base") and extra == nil)
  end
  assert(Fallback(read, {}, "absent") == "absent")
  assert(Fallback(read, {x=false,y=false}, "absent") == 1)
  for _, value in ipairs({ false, 0, "text" }) do
    local src = { x = value }
    assert(SelectAnd(read, src) == (value and 1))
    assert(SelectOr(read, src) == (value or "empty"))
    assert(SelectTruthy(read, src) == (value or true))
  end
  assert(SelectAnd(read, {}) == nil and SelectOr(read, {}) == "empty")
  assert(SelectTruthy(read, {}) == true)
  local src = { value = 7, f = function() return 9, "unused" end }
  local a, b, extra = Forward(read, src, function(k, v) return k + v, 0 end, 3)
  assert(a == 10 and b == 3 and extra == nil)
  a, b, extra = Short(read, src, "f")
  assert(a == 9 and b == "f" and extra == nil)
  assert(Small(function() return 3, 7 end))
  assert(Below(function(i) return i, 7 end, 3))
  assert(Sized(function() return {false} end))
  local function pair(...)
    assert(select('#', ...) == 3)
    local a, b, c = ...
    assert(a == nil and b == 1 and c == false)
  end
  pair(Pair(function() end, 1, false))
  local obj = {key = 3}
  local same, key = Reuse(function() return obj end)
  assert(same == obj and key == 3)
  assert(Unchanged(3))
  local log = ""
  local function effect(x)
    log = log .. "a"
    return x, 5
  end
  local function single(expected, ...)
    assert(select('#', ...) == 1)
    assert(expected == (...))
  end
  local row = {read = read, first = 2, last = 3}
  local function create() return {value = 21}, false end
  local factory = {open = create}
  local published, extra = Expose(factory)
  assert(published:get() == 21 and extra == nil)
  assert(ExposeCall(create):get() == 21)
  local getCopy
  local product = CapturedCopy(factory, function(get) getCopy = get end)
  assert(getCopy() == product)
  single(-1, Rank(row))
  local observations = 0
  single(-1, RankAfterRelease(row, function() return row end, function(item)
    observations = observations + 1
    if observations == 1 then assert(item == row) else assert(item == nil) end
  end))
  assert(observations == 2)
  local comparisons = ""
  local mt = {__lt = function(x, y)
    comparisons = comparisons .. x[1] .. y[1]
    return x[1] < y[1]
  end}
  local left, right = setmetatable({1}, mt), setmetatable({2}, mt)
  single(-1, Rank({first = left, last = right, read = read}))
  assert(comparisons == "12")
  comparisons = ""
  single(1, Rank({first = right, last = left, read = read}))
  assert(comparisons == "2112")
  row.last = 2
  single(0, Rank(row))
  row.last = 1
  single(1, Rank(row))
  local saved
  local function keep(get) saved = get end
  single(1, Pick(row, keep))
  assert(saved() == 1)
  row.first = false
  single(false, Pick(row, keep))
  assert(saved() == false)
  single(nil, Apply(nil, effect))
  single(false, Apply(false, effect))
  single(0, Apply(0, effect))
  single(nil, Scalar(1, function() end))
  single(false, Scalar(false, effect))
  single(8, First(4, 8, 6))
  single(nil, First(4))
  local function empty()
    log = log .. "z"
    return false, 5
  end
  single(9, Read(empty, 9))
  single(false, Branch(true, empty, false))
  single(7, Branch(false, empty, false))
  single(false, Default(false, false, 3))
  single(nil, Default(true, false, nil))
  local read
  single(3, Saved(2, function(x) return x + 1, x end, function(fn) read = fn end))
  assert(read() == 3)
  single(false, Snapshot(false, 4))
  single(12, Twice(function() log = log .. "b" return {field = 12} end))
  single(false, ProbeFirst(1, empty, function() log = log .. "c" return false end))
  assert(log == "aazzbzc")
  return log
"#,
  inspect,
};
fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in [
    "Apply", "Read", "Scalar", "First", "Branch", "Default", "Below", "Pair",
  ] {
    let part = body(name);
    assert!(!part.contains("local ") && !part.contains(" = "), "{part}");
  }
  for (name, operator) in [
    ("SelectAnd", " and "),
    ("SelectOr", " or "),
    ("SelectTruthy", " or "),
  ] {
    let code = body(name);
    assert!(
      code.contains("local ") && code.contains(operator) && !code.contains("if "),
      "{code}"
    );
  }
  for name in ["Expose", "ExposeCall"] {
    let part = body(name);
    assert_eq!(part.matches("local ").count(), 1, "{part}");
  }
  let captured = body("CapturedCopy");
  assert_eq!(captured.matches("local ").count(), 2, "{captured}");
  for name in ["Rank", "RankAfterRelease"] {
    let rank = body(name);
    assert!(
      rank.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("return ") && line.contains(" and -1 or ")
      }),
      "{rank}"
    );
  }
  let resolver = body("ResolveAt");
  assert!(
    resolver.contains(" or ") && !resolver.contains("if "),
    "{resolver}"
  );
  assert!(body("Fallback").contains("local "), "{source}");
  // Both call arguments reserve space, including the last result.
  // Calling a computed field with no arguments can use one fewer slot.
  assert!(!body("Forward").contains("local "), "{source}");
  assert!(body("Short").contains("local "), "{source}");
  assert!(body("First").contains("return (...)"), "{source}");
  assert!(body("Scalar").contains("return ("), "{source}");
  assert!(body("Twice").contains("local "), "{source}");
  // The argument of read(index) already reserves the slot needed
  // for a boolean result. A zero-argument call need not reserve it.
  assert!(body("Small").contains("local "), "{source}");
  // __len can produce an object with its own __le metamethod.
  assert!(body("Sized").contains("local "), "{source}");
  if !stripped {
    for code in [
      "return read(index) < 5",
      "local n = read()\n  return n < 5",
      "return #list >= 1",
      "return read(), ...",
      "return x, x.key",
      "local old = value",
      "return x and action(x)",
      "return input() or fallback",
      "x = action(x)\n  return x",
      "local choice = a",
      "return x and x.field",
      "x = probe()\n  return test() and x",
    ] {
      assert!(source.contains(code), "missing {code}\n{source}");
    }
  }
}
