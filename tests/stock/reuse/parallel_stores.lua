-- An unchanged final destination can leave earlier copies in the
-- assignment. A callback can see the slots they occupy, even when the
-- next test or result immediately reuses them.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function token(i)
  local value = {}
  held[i] = value
  return value
end

local function spill()
  local a, b, c = token(1), token(2), token(3)
  return {}
end

local function observe()
  collectgarbage()
  print(held[1] ~= nil, held[2] ~= nil, held[3] ~= nil)
end

local target = setmetatable({}, { __newindex = observe })
local src = setmetatable({}, { __index = function() observe() return target end })
local function saved(spill, src, target)
  local first = spill()
  src.item.name, target = target, target
  return 7
end

local function pending(spill, src, target, tag, enabled)
  local first = spill()
  target.name, target, enabled = src.item, target, enabled
  target.ready = tag
  local result = src
  return result
end

local function selected(src, target, tag, enabled)
  target.name, target, enabled = src.item, target, enabled
  local result = enabled or tag
  return result
end

local function pair(src, target, tag, enabled)
  target.name, target, enabled = src.item, target, enabled
  local a, b = src, tag
  return a, b
end

print(saved(spill, src, target))
print(pending(spill, src, target, 2, true) == src)
print(selected(src, target, 4, false))
local a, b = pair(src, target, 6, false)
print(a == src, b)
