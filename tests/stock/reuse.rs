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
  // Both comparison operands stay below the selected value's temporary.
  r#"local function choose(a, b, x, y)
  local value
  if not value then
    local left = a[x] or 0
    local right = b[y] or 0
    value = left < right and a and a.value or b.default[y]
  end
  return value
end
print(choose({1, value=7}, {2}, 1, 1))"#,
  // A final copy out of a short-circuit expression preserves its result slot.
  r#"local function select_value(cond, prev, row)
  if cond then
    local value = row.x or row.y
    prev = value
  end
  return prev
end
print(select_value(true, 0, {y=3}))"#,
  // A parallel store and a following literal assignment reuse the loop frame.
  r#"local function save(items, emit)
  do
    local a, b = 0, 1
    local xs, ys = {}, {}
    for i, item in ipairs(items) do
      xs[i], ys[i] = a, b
      a, b = 0, item
      emit(xs[i], ys[i])
    end
  end
  local n = emit(12)
  for _, item in ipairs(items) do emit(n, item) end
end
save({4, 9}, function(...) print(...) return 3 end)"#,
  // An upvalue lookup uses the receiver slot of a computed key.
  r#"local t = {k = 7}
local function lookup(item, result)
  local enabled = item.test
  result = t[item.section.key]
  return result, enabled
end
print(lookup({section={key="k"}, test=true}))"#,
  // The until comparison still runs in the scope of both body locals.
  r#"local function read(state, get)
  local n
  repeat
    local row = get(state)
    if not row then break end
    local key = row.key
    if not key then break end
    n = row.value
    print(key, n)
  until n >= state.limit
end
read({limit=3}, function() return {key="x", value=5} end)"#,
  // An outer record key can first be read in a deeply nested value.
  r#"local function use(t) print(t.a.b.y.c.x) end
use({a={b={y={c={x="one"}}, z={b={x="one"}}, other={b={x="one"}}}}})"#,
  // An upvalue key can precede its table in a parallel assignment.
  r#"local a,b,key = {},{},"part"
local function clear()
  a[key], b[key] = nil, nil
end
clear()
print(a[key],b[key])"#,
  // The call producing a key precedes the call producing the stored value.
  r#"local state = {}
local function save(input, value)
  local key = input()
  state[key] = value()
  print(type(state))
end
save(function() return "k" end,function() return 5 end)
print(state.k)"#,
  // The nil operand precedes the call in constant order.
  r#"local function empty(t)
  return nil == next(t)
end
print(empty({}),empty({1}))"#,
  // A copied local and its parameter have different lifetimes.
  r#"local function check(value)
  local other = value
  if not other then other = 7 end
  print(other)
end
check(false)"#,
  // The second choice tests the completed result of the first.
  r#"local function choose(ok, obj, f, t)
  local value = ok and obj.x == 0 and f(obj)
  t = value or t
  return t
end
print(choose(true,{x=0},type,"empty"))"#,
  // Overflowing literals load both infinities directly.
  r#"print(1e999, -1e999)"#,
  // An earlier assignment and a later loop declaration reuse a result frame.
  r#"local function process(read)
  local a,b,status
  repeat
    a,b = read(3,4)
  until a
  print(a,b)
  while true do
    status = read(1)
    print(status)
    local id, count = read(4,6)
    if id then return count end
  end
end
print(process(function(...) return ... end))"#,
  // The implicit return still records both locals after two explicit exits.
  r#"local function less(x, y, f)
  local a = f(x)
  local b = f(y)
  if a < b then return x else return y end
end
print(less("a","bc",string.len))"#,
  // A method can consume a choice inside a compound loop condition.
  r#"local function trim(lines, first, last)
  while last > first and (lines[last] or ""):match("^%s*$") do
    last = last - 1
  end
  return last
end
print(trim({"x", " "},1,3))"#,
  // Two comparisons guard a pair of calls with their own fallback.
  r#"local function pick(row,f,g)
  return (row.kind == 1 or row.kind == 2) and (f(row) or g(row))
end
print(pick({kind=2}, function() end, type))"#,
  // The key is computed after selecting the receiver.
  r#"local function get(args, t)
  local item = not args[2] and t.key and (t.map or {})[t.key]
  if item then return item end
end
print(get({}, {map={x=6}, key="x"}))"#,
  // Two consecutive skips over breaks belong to different conditions.
  r#"local function scan(rows)
  local i = 1
  while i <= #rows do
    local row = rows[i]
    if row then
      if row.left or row.right then
        print(i)
        if row.done then i=i+1 else break end
      else break end
    else i=i+1 end
  end
  return i
end
print(scan({{left=true,done=true}, {}}))"#,
  // The right operand can change a captured left operand before subtraction.
  r#"local function run(install, now, get)
  local result
  do
    local deadline
    install(function(t) deadline = t end)
    while true do
      local timeout = deadline and deadline - now() or 0
      result = get(timeout)
      if result then break end
    end
  end
  return result
end
local update
print(run(function(set) update = set set(7) end,
  function() update(11) return 3 end, tostring))"#,
  // The tested field stays bound while the first constructor is allocated.
  r#"local function group(list, read)
  local out
  while true do
    local key = list[read()]
    if key ~= "a" then break end
    if not out then out = { count=0 } end
    out.count = out.count + 1
  end
  return out.count
end
local i=0
print(group({"a","a","b"},function() i=i+1 return i end))"#,
  // The inner break and the enclosing else-break have separate exits.
  r#"local function choose(a, stop)
  local i=1
  while true do
    local x = a[i]
    if x then
      if x.done then
        if stop then break end
        i=i+2
      else
        i=i+1
        if stop then print(i) end
      end
    else
      break
    end
  end
  return i
end
print(choose({ {},{done=true} },true))"#,
];
