//! A final write can feed a return when the operand runs in the same order.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Invoke(build, spec, key)
    local run = build(spec)
    return run(key)
  end
  function Member(load, id)
    local row = load(id)
    return row.name
  end
  function Unlock(open, ...)
    local reader = open()
    return reader:read(...)
  end
  function Scalar(produce, use)
    local value = produce()
    return use(value)
  end
  function Select(t, key)
    local k = key()
    return t[k]
  end
  function Pair(flag, read)
    local value = read()
    return flag, value
  end
  function Preserve(source, data)
    local value = source()
    return data:read(value)
  end
  function Lookup(source, data)
    local value = source()
    return data.read(value)
  end
  function Sum(point)
    local x,y=point.x,point.y
    return x+y
  end
  function Concat(point)
    local first,last=point.first,point.last
    return first..last
  end
  function Pass(point, send)
    local x,y=point.x,point.y
    return send(x,y)
  end
  function Index(point)
    local key,dict=point.key,point.dict
    return dict[key]
  end
  function Reverse(point)
    local x,y=point.x,point.y
    return y+x
  end
  function Reversed(point)
    local x,y=point.x,point.y
    return y,x
  end
  function Conditional(flag, read)
    local value = read()
    return flag and value
  end
  function Captured(initial, other)
    local x = initial
    local function replace()
      x = other
      return "id"
    end
    local prev = x
    return prev[replace()], x.id
  end
  function Stable(check, supply)
    local old = supply()
    return check(old, old)
  end
  function Complex(format, x, y, z)
    local a = format(x,y,z)
    return a(x.y.z[1], x.y.z[2])
  end
  function Access(mk, k)
    local x = mk()
    return x[k()]
  end
  function Several(read, other)
    local x = read()
    return x.id, other()
  end
  function Alias(use, ...)
    local v = ...
    return use(v)
  end
  function Snapshot(initial)
    local tbl = initial
    local function first(change)
      local key = change()
      return tbl[key]
    end
    local function second(change)
      local obj = tbl
      return obj[change()]
    end
    local function third(change)
      local f = change()
      return tbl, f
    end
    local function set(value)
      tbl = value
      return "id"
    end
    return first, second, third, set
  end
  function List(key, name, get)
    local value = get()
    return key, value, name
  end
  function Exports()
    local function map(x) return x end
    return { map = map }
  end
  function Message(name, source)
    local text = "Could not load module %s from source %s. Check the module search path."
    return text:format(name, source)
  end
  function Chain(build, key)
    local first = build()()
    return first(key)
  end
"#,
  exercise: r#"
  local point = { x = 20, y = 7, first = "Ada", last = " Lovelace", key = "id", dict = { id = 53 } }
  assert(Sum(point) == 27 and Reverse(point) == 27)
  assert(Concat(point) == "Ada Lovelace" and Index(point) == 53)
  local right, left = Reversed(point)
  assert(left == 20 and right == 7)
  assert(Pass(point, function(a, b) return a - b end) == 13)
  local n = 0
  local function read()
    n = n + 1
    return { id = n, name = "A" }, false, nil
  end
  local function build(spec)
    return function(key) return spec, key, nil end, "extra"
  end
  local function count(...) return select('#', ...) end
  assert(count(Invoke(build, "a", 7)) == 3)
  assert(Member(read, 9) == "A" and n == 1)
  local function open()
    return { read = function(self, ...) return self.id, ... end, id = 5 }
  end
  local id, x, y, z = Unlock(open, 1, nil, 2)
  assert(id == 5 and x == 1 and y == nil and z == 2)
  assert(Scalar(read, count) == 1 and n == 2)
  assert(Scalar(function() end, count) == 1)
  assert(Select({ answer = 9 }, function() return "answer", 2 end) == 9)
  assert(count(Pair(true, read)) == 2 and n == 3)
  local a, b = { id = 1 }, { id = 2 }
  local old, new = Captured(a, b)
  assert(old == 1 and new == 2)
  local seen
  local api = setmetatable({}, { __index = function()
    seen = n
    return function(...) return select('#', ...) end
  end })
  assert(Preserve(read, api) == 2 and seen == 4)
  assert(Lookup(read, api) == 1 and seen == 5)
  assert(Conditional(false, read) == false and n == 6)
  assert(not pcall(Conditional, false, function() error("stop") end))
  assert(Stable(rawequal, read) and n == 7)
  local value = Access(read, function()
    assert(n == 8)
    return "id"
  end)
  assert(value == 8)
  local x, y, z, w = Several(read, read)
  assert(x == 9 and y.id == 10 and z == false and w == nil and n == 10)
  local weak = setmetatable({}, {__mode="v"})
  local function read_item()
    local item = {id=1}
    weak[1] = item
    return item
  end
  local function check_item()
    collectgarbage()
    return weak[1] ~= nil
  end
  local value,held = Several(read_item,check_item)
  assert(value == 1 and held)
  assert(Alias(count, 1, nil, 2) == 1 and Alias(count) == 1)
  local spec = { y = { z = { 1, 2 } } }
  assert(Complex(build, spec) == spec)
  local a,b={id=1},{id=2}
  local first, second, third, set=Snapshot(a)
  local function replace() return set(b) end
  assert(first(replace)==2)
  set(a)
  assert(second(replace)==1)
  set(a)
  local obj,k=third(replace)
  assert(obj==b and k=="id")
  local key, stored, name = List("a", "b", function() return 17, 20 end)
  assert(key == "a" and stored == 17 and name == "b")
  assert(Exports().map(12) == 12)
  assert(Message("test", "x"):find("module test from source x", 1, true))
  local function factory() return function() return count end end
  assert(Chain(factory, 1) == 1)
  return tostring(n)
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in ["Invoke", "Member", "Scalar", "Pair", "Access", "Alias"] {
    let body = function(source, name);
    assert!(!body.contains("local "), "{body}");
  }
  for name in [
    "Unlock",
    "Select",
    "Several",
    "Preserve",
    "Lookup",
    "Conditional",
    "Captured",
    "Stable",
    "Complex",
    "Message",
    "List",
    "Chain",
  ] {
    let body = function(source, name);
    assert!(body.contains("local "), "{body}");
  }
  for (name, locals) in [
    ("Sum", "x, y"),
    ("Pass", "x, y"),
    ("Index", "key, dict"),
    ("Reverse", "x, y"),
    ("Reversed", "x, y"),
    ("Concat", "first, last"),
  ] {
    let body = function(source, name);
    assert!(body.contains(&format!("local {locals} = ")), "{body}");
  }
  if !stripped {
    for part in [
      "return build(spec)(key)",
      "return load(id).name",
      "local reader = open()\n  return reader:read(...)",
      "return use((produce()))",
      "local k = key()\n  return t[k]",
      "return flag, (read())",
      "return prev[replace()], x.id",
      "return use((...))",
      "return x.id, other()",
      "local function map(",
      "return { map = map }",
    ] {
      assert!(source.contains(part), "missing {part}\n{source}");
    }
  }
}
