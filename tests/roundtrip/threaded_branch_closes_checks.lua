local lines = {"one", "two", "", "four"}
local function nextLine() return table.remove(lines, 1) end
assert(collect(nextLine) == 2)
assert(collect(nextLine) == 1)
local out = {run = function() return 5 end, keep = true}
merge(out, {run = 4, add = 1, keep = false})
assert(out.run() == 9 and out.add == 1 and out.keep)
local function make(key)
  if key == 1 then return "right", "a", 2 end
  return 3, 4
end
local x, y, z = wrapResult(1, make)()
assert(x == "right" and y == 3 and z == 4)
local function apply(fn) fn() end
local function prepare() return true, {name = "count", count = 2, next = 6} end
assert(choose(true, prepare, apply) == 8)
assert(choose(false, prepare, apply) == false)
local function id(v) return v end
local function first(_, i) return i end
assert(dispatch({false, {read = function(n) return n + 1 end}}, first, id)() == 3)
local saved = {}
local function save(fn) saved[#saved + 1] = fn end
assert(visit({{k = "a"}, {k = "b", value = 13}, {k = "c"}}, save))
bind({{name = "skip"}, {name = "x", value = 42, active = true}}, save)
local key, n = saved[1]()
assert(key == "b" and n == 13)
local label, value = saved[2]()
assert(label == "x" and value == 42)
