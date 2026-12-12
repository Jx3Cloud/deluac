assert(bracket(6)() == "[6]")
assert(divide(8, 2)() == 12)
local t = makeTable(10)
assert(t.read() == 10 and t.get() == t)
t.write(42)
assert(t.read() == 42)
local log = {}
local function emit(a, b)
  log[#log + 1] = {a, b}
end
local function get(v) return v * 2 end
process({a = 1, b = 4, left = 8, x = math.pi, y = 2}, emit, get)
assert(#log == 5)
assert(log[1][1] == 2 and log[1][2] == 4)
assert(log[2][1] == 7 and log[2][2] == 14)
assert(log[3][1] == 8 and log[3][2] == 10)
assert(log[4][1] == 1 and log[4][2] == 1)
assert(log[5][1] == math.pi + 2 + 8 and log[5][2] == nil)
