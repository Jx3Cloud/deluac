-- A field lookup can observe when the receiver is saved, and
-- a field store can observe the slot used to evaluate its key.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(i)
  local object = {}
  held[i] = object
  return object
end
local function spill()
  local a, b, c, d = hold(1), hold(2), hold(3), hold(4)
end
local function mark(key, value)
  collectgarbage()
  print(key, value, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
end
local function call(self, argument)
  return self ~= nil, argument
end
local data = setmetatable({}, {
  __index = function(t, key)
    mark(key)
    if key == "child" then return t end
    if key == "call" then return call end
    return true
  end,
  __newindex = function(_, key, value)
    mark(key, value)
  end
})
local function explicit(spill, src, enabled)
  spill()
  return src.call(src, enabled)
end
local function method(spill, src, enabled)
  spill()
  return src:call(enabled)
end
local function store(spill, src, enabled)
  spill()
  local saved = src.x
  local value = false
  src[enabled or "key"] = value
  return src.last
end
local function copy(spill, src, enabled)
  spill()
  local saved = src.x
  local value = enabled
  src[enabled or "key"] = value
  return src.last
end
for _, f in ipairs({ explicit, method, store, copy }) do
  print(f(spill, data, true))
  print(f(spill, data, nil))
end
-- Computing the receiver reuses a slot from the old group before
-- the call in the key reuses the next slot.
local function results()
  local a, b, c = hold(1), hold(2), hold(3)
  return a, b, c
end
local function key(i)
  mark("key")
  return i
end
local function nested(results, src, enabled, key)
  do
    local a, b, c = results()
  end
  local v = enabled
  src.child[key(1)] = v
  return src.last
end
print(nested(results, data, true, key))
