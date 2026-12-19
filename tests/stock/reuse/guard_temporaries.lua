-- A slot below a test can keep its temporary alive through a write.
-- Force collection from the next lookup, before it replaces that value.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function token(i)
  local value = {}
  held[i] = value
  return value
end
local src = setmetatable({}, {
  __index = function(_, key)
    if key == "item" then return token(1) end
    if key == "other" then return token(2) end
    collectgarbage()
    print(held[1] ~= nil, held[2] ~= nil, held[3] ~= nil)
    return 7
  end
})
local function get(a, b, c, d, e, f, g, h)
  local result = token(3)
  return result, true
end
local function same(src)
  local value = false
  if src.item then value = false else value = false end
  return src.last, value
end
local function prior(src, flag)
  local value = flag
  local padding = 1
  if src.item or true then value = 1 else value = 2 end
  return src.last, value
end
local function optional(src, flag)
  local value
  if flag or src.item then value = 1 end
  value = 2
  return src.last, value
end
local function direct(src, get)
  local value = 0
  if get() then value = 1 end
  value = 2
  return src.last, value
end
local function argument(src, get)
  local value = 0
  src.ready = true
  if get(src.item) then value = 1 else value = 1 end
  return value, src.last
end
local function compound(src, flag)
  local value = 0
  if src.item and not flag then value = 1 end
  value = 2
  return src.last, value
end
local function compared(src)
  local value = 0
  if src.item == src.other then value = 1 end
  value = 2
  return src.last, value
end
local function spread(src, get, ...)
  local value = false
  if get(...) then value = 1 end
  value = 2
  return src.last, value
end
local function nested(src, get, ...)
  local value
  if get(src.item, get()) then value = 1 else value = 1 end
  return value, src.last
end
local function contradiction(src, flag)
  local value = false
  if src.item and flag and not flag then error("unreachable") end
  value = 2
  return src.last, value
end
local function choice(src, flag, get)
  local value = 0
  if not (flag and get()) then
    value = 1
  elseif flag then
    value = 1
  else
    value = 3
  end
  src.choice = value
  return src.last
end

print(same(src))
print(prior(src, true))
print(optional(src, false))
print(optional(src, true))
print(direct(src, get))
print(argument(src, get))
print(compound(src, false))
print(compound(src, true))
print(compared(src))
print(spread(src, get, 1, 2))
print(nested(src, get))
print(contradiction(src, true))
print(choice(src, true, get))
