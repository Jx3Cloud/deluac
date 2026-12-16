//! Use unambiguous roles without replacing an input's original debug name.
use super::Case;

pub(super) const CASE: Case = Case {
  program: r#"
  function Split(subject, pat, pos)
    local a,b = string.find(subject, pat, pos, true)
    if a then return string.sub(subject, a, b) end
  end
  function Collect(list, cmp, fn)
    table.sort(list, cmp)
    for i,v in ipairs(list) do fn(i,v) end
    return table.concat(list, ",")
  end
  function Load(file, flags)
    local stream, message = io.open(file, flags)
    if stream then return stream:read("*a") end
    return nil, message
  end
  function Put(t, k, v)
    t[k] = v
    return t[k]
  end
  function Register(foo)
    local function calc(n)
      if n > 1 then return n * calc(n-1) end
      return 1
    end
    foo.factorial = calc
    return calc(5)
  end
  function New()
    local function add(x,y) return x + y end
    return {sum = add, zero = add(0,0)}
  end
  function Aliases(m)
    local function shared() return 1 end
    m.foo, m.bar = shared, shared
    return shared()
  end
  function Echo(x,y)
    local a = string.match(x,y)
    local b = string.match(y,x)
    return a, b
  end
  function Rebind(a)
    local b = string.gsub(a, "x", "y")
    a = 5
    return b, a
  end
  function Fake(lib, a,b,c)
    return lib.find(a,b,c)
  end
  function Receive(subject, position)
    return string.sub(subject, position), text, start
  end
  function Record(make)
    local x = make()
    local result = { item = x }
    return x, result
  end
  function Observe(x)
    local function read() return x end
    return string.lower(x), read
  end
  function Inputs(a,b,c)
    table.insert(a, b, c)
    return a
  end
"#,
  exercise: r#"
  assert(Split("abc123", "bc", 1) == "bc")
  local log = ""
  local ordered = Collect({"c", "a", "b"}, function(a, b) return a < b end,
    function(i, v) log = log .. i .. v end)
  assert(ordered == "a,b,c" and log == "1a2b3c")
  local library = io
  io = {open = function(file, mode) return nil, file .. mode end}
  local data, message = Load("name", "r")
  io = library
  assert(data == nil and message == "namer")
  local api = {}
  assert(Put(api, "x", 3) == 3 and api.x == 3)
  assert(Register(api) == 120 and api.factorial(3) == 6)
  local new = New()
  assert(new.sum(1, 2) == 3 and new.zero == 0)
  assert(Aliases(api) == 1 and api.foo == api.bar)
  local s, t = Echo("abc", "a")
  assert(s == "a" and t == nil)
  local replaced, n = Rebind("xyz")
  assert(replaced == "yyz" and n == 5)
  assert(Fake({find = string.find}, "hey", "y", 1) == 3)
  text, start = "global", 4
  local tail, name, pos = Receive("abc", 2)
  assert(tail == "bc" and name == text and pos == start)
  local item, record = Record(function() return {} end)
  assert(record.item == item)
  local lowered, original = Observe("Case")
  assert(lowered == "case" and original() == "Case")
  assert(table.concat(Inputs({"x", "z"}, 2, "y")) == "xyz")
  return log
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let check = |part: &str| assert!(source.contains(part), "missing {part}\n{source}");
  if !stripped {
    check("function Split(subject, pat, pos)");
    check("local function calc(n)");
    check("local function add(x, y)");
    return;
  }
  for part in [
    "Split(text, pattern, init)",
    "start, finish = string.find(text, pattern, init, true)",
    "Collect(items, compare, ",
    "Load(path, mode)",
    "Put(tbl, key, value)",
    "Inputs(items, index, value)",
    "local function factorial(",
    "arg1.factorial = factorial",
    "local function sum(",
    "sum = sum",
    "local item = arg1()",
    "arg1.foo, arg1.bar = value2, value2",
    "Echo(arg1, arg2)",
    "Rebind(arg1)",
    "Observe(arg1)",
    "Fake(arg1, arg2, arg3, arg4)",
    "return string.sub(text_2, start_2), text, start",
  ] {
    check(part);
  }
}
