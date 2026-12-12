local seen = {}
local function record(v)
  seen[#seen + 1] = v
end
local obj = { value = 7 }
function obj:get() return self.value end
function obj:default()
  record("default")
  return 9
end
resolve(obj, record)
obj.value = false
resolve(obj, record)
assert(table.concat(seen, ",") == "7,default,9")
assert(count({ major = 1, minor = 2, patch = 5 }) == 35)

local out = store({ offset = 2, marker = "a", step = 3 }, {})
assert(out.tag == "a" and out.pos == 5)
local src = { start = 4, n = 0 }
function src:shift() return 2 end
function src:part(step)
  self.n = self.n + step
  return self.n
end
assert(accumulate(src) == 10 and src.n == 4)
