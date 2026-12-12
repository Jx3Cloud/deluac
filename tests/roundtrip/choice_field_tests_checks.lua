local n = 0
local function next_key()
  n = n + 1
  if n < 4 then return n end
end
local blocked = { true, true }
assert(scan(next_key, {}, blocked) == 3)
n = 0
assert(scan(next_key, { skip = {} }, blocked) == 1)
n = 0
assert(scan(next_key, {}, { true, true, true }) == nil and n == 4)

local calls = 0
local function lookup(v)
  calls = calls + 1
  return v.info
end
assert(check(2, lookup) and not check("zzz", lookup))
assert(calls == 0)
assert(not check({}, lookup))
assert(check({ info = { ok = true } }, lookup))
assert(calls == 2)

local source = { error = { message = "empty" } }
function source:peek() return self.key end
function source:visit(key) self.visited = key end
function source:fetch() return self.visited, 42, true end
local a, b, c = read(source)
assert(a == nil and b == "empty" and c == nil)
source.key = "answer"
a, b, c = read(source)
assert(a == "answer" and b == 42 and c == true)
