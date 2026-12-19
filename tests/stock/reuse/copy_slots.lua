-- A parallel copy can briefly occupy the next result slot.
-- Leaving it in scope or dropping a sibling of a nil initializer
-- changes how many of a previous call's values a lookup can see.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function token(i)
  local value = {}
  held[i] = value
  return value
end
local function spill()
  local a, b, c, d = token(1), token(2), token(3), token(4)
end
local function observe()
  collectgarbage()
  print(held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
end
local src = setmetatable({}, { __index = observe, __newindex = observe })

local function same(spill, src, input)
  local a, b = input, 1
  spill()
  a, b = a, b
  return src.last, a, b
end
local function store(spill, src, input)
  local a, b = input, 1
  spill()
  a, b = a, b
  src.mark = a
  return src.last, a, b
end
local function sibling(spill, src)
  local prior = src.first
  local a, b
  spill()
  a = nil
  return src.last, a, b
end
local function clear(spill, src, yes)
  local a, b
  spill()
  if yes then a, b = nil, nil end
  return src.last, a, b
end
local function named(spill, src, input)
  local a, b = input, 1
  spill()
  local saved = a
  a = saved
  return src.last, a, b
end

print(same(spill, src, true))
print(store(spill, src, false))
print(sibling(spill, src))
print(clear(spill, src, true))
print(clear(spill, src, false))
print(named(spill, src, 4))
