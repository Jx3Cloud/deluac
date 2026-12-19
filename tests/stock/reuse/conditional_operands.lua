-- A logical assignment can reuse a tested operand's slot. Both
-- edges of the branch below leave that slot alone.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
-- The extra parameters put the callee's own local beyond the caller's
-- frame. Only the returned operand can keep the object alive.
local function object(a, b, c, d)
  local t = {}
  held[1] = t
  return t
end
local function observe(event)
  collectgarbage()
  print(event, held[1] ~= nil)
end
local src = setmetatable({}, {
  __index = function(_, key)
    if key == "x" then return object() end
    observe(key)
  end,
  __newindex = function(_, key) observe(key) end
})
local function from_field(src)
  local value
  if src.x then value = 1 else value = 0 end
  return src.last, value
end
local function from_guard(enabled, src)
  local value
  if enabled or src.x then value = true else value = false end
  return src.last, value
end
local function from_call(make, src)
  local value
  if make() then value = 1 else value = 0 end
  src.done = value
  return src.last
end
local function from_compare(src)
  for i = 1, 2 do
    local value
    if src.x ~= false then value = "ok" else value = "empty" end
    print(src.last, value)
  end
end
local function same_value(src, enabled)
  local value
  if not enabled and src.x then value = not enabled else value = true end
  return src.last, value
end
local function lookup_first(src, enabled, ...)
  local value
  if src.x and not enabled then value = not enabled else value = true end
  return src.last, value
end
local function same_store(make, src)
  local value
  if make(6, src) then value = 7 else value = 7 end
  src.done = value
  return value
end
print(same_store(object, src))
print(lookup_first(src, false))
print(lookup_first(src, true))
print(same_value(src, false))
print(same_value(src, true))
print(from_field(src))
print(from_guard(false, src))
print(from_guard(true, src))
from_call(object, src)
from_compare(src)
