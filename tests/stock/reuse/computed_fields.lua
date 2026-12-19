-- A computed key or value can occupy a local through the store. The
-- next local determines how many of the caller's slots are visible
-- when the metamethod forces a collection.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function observe()
  collectgarbage()
  for i = 1, 5 do print(held[i] ~= nil) end
end

local function spill()
  local a, b, c, d, e = {}, {}, {}, {}, {}
  held[1], held[2], held[3], held[4], held[5] = a, b, c, d, e
  return 3
end

local function computed_key(save, target, tag)
  local previous = save()
  local key = tag + 1
  target[key] = tag
  local result = tag
  return result
end

local function computed_value(save, target, tag)
  local previous = save()
  local value = -tag
  target.tag = value
  local result = tag
  return result
end

local function inline_key(save, target, tag)
  local previous = save()
  target[tag + 1] = tag
  local result = tag
  return result
end

local target = setmetatable({}, { __newindex = observe })
print(computed_key(spill, target, 7))
print(computed_value(spill, target, 7))
print(inline_key(spill, target, 7))
