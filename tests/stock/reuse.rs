//! The same operand lifetimes occur on every supported Lua dialect.

pub const CASES: &[&str] = &[
  // A conditional argument follows a group of copied call results.
  r#"local function inputs() return 5, 6 end
local function fold(p, q) return p + q, p end
local a, b, c, d = inputs()
a, b, c, d = fold(inputs()), fold(inputs())
print(a == b and c ~= nil and d == nil)"#,
  // The final target was unchanged. Its predecessor took one vararg.
  r#"local function rotate(x, y, z, ...)
  x, y, z = x + 4, ..., z
  print(y == ..., x, z)
  return x, y, z
end
print(rotate(5, 6, 7, 8, 9))"#,
  // A later closure captures slots previously used for two call results.
  r#"local function collect(pair)
  local saved = {}
  do
    local first = 7
    do
      local second = first + 5
      local a, b = pair(second)
      print(a, b)
      saved[2] = function() return second end
    end
    saved[1] = function() return first end
  end
  print(saved[1](), saved[2]())
  local left, mid, right = 1, 2, 3
  local function cb() return left, right end
  print(cb())
end
collect(function(x) return x * 2, x * 3 end)"#,
  // A shorter scope must keep its parallel declaration inside the block.
  r#"local function run(get)
  do
    local n = get and 3 or 7
    local a, b = get(n)
    print(a, b, n)
  end
  do
    local v = get(6)
    local a, b = get(7)
    print(v, a, b)
  end
  print(3)
  local ignored = 6
  local last = 12
  local function cb() return last end
  print(cb())
end
run(function(x) return x, x + 1 end)"#,
  // A closure used in the call captures a local below the call frame.
  r#"local function wrap(build)
  do
    local first = {}
    local result = build({}, {get = function() return first[1] end})
    print(result())
    local second = 9
    local f = function() return second end
    print(f())
  end
  print("end")
end
wrap(function(_, t) return t.get end)"#,
  // The field receiver reuses the first table's slot before a new
  // table gets captured in the same register.
  r#"local function info(get)
  do
    local t = {}
    for i = 1, 5 do t[i] = i * i end
    local b = get(t)
    print(b)
  end
  _G.flag = 3
  local t = {}
  local function read() return t[1] end
  print(read())
end
info(function(t) return t[5] end)"#,
  // A copied receiver stays allocated across the call and field store.
  r#"local function assign(t, name, update)
  local target = t
  target[name] = update()
  return t[name]
end
print(assign({}, "ready", function() return true end))"#,
  // Evaluating the key changes which table the global refers to.
  r#"local function update(key)
  local target = Current
  target[key()] = 42
  return Current[Selected]
end
local original = {}
Current, Selected = original, "id"
local function swap()
  Current = {id=17}
  return Selected
end
print(update(swap), original.id)"#,
];
