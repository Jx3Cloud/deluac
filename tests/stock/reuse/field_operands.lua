-- The next allocation can start above the last use of a table, key or
-- value. A literal store can rely on the final copy for the slot that
-- keeps a token alive during __newindex.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function observe()
  collectgarbage()
  print(held[1] ~= nil)
end

local target = setmetatable({}, { __newindex = observe })
local function create()
  local token = {}
  held[1] = token
  return target
end

local function literal(create)
  local item = create()
  item.ready = true
  local result = item
  return result
end

local function receiver(create, other, tag)
  local item = create()
  item.ready = tag
  local result = tag
  return result
end

local function key(create, other, tag)
  local item = create()
  other[item] = tag
  local result = tag
  return result
end

local function value(create, other, tag)
  local item = create()
  other.ready = item
  local result = tag
  return result
end

local function named(create, target, enabled)
  local item = target
  item.ready = create()
  if enabled then return enabled, target end
  return 1
end

local function chosen(create, target, tag, enabled)
  local item = enabled and target or create()
  item.ready = tag
  local result = enabled or tag
  return result
end

print(literal(create) == target)
print(receiver(create, target, 1))
print(key(create, target, 2))
print(value(create, target, 3))
print(select('#', named(create, target, true)))
print(chosen(create, target, 4, false))
