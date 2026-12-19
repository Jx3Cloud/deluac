-- A store can read any member of an existing group. The hidden
-- lookup result stays above the entire group until the next lookup.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function check(key)
  collectgarbage()
  print(key, held[1] ~= nil)
end
local src = setmetatable({}, {
  __index = function(_, key)
    check(key)
    if key == "x" then
      local value = {}
      held[1] = value
      return value
    end
  end,
  __newindex = function(_, key, value)
    check(key)
    print(value)
  end
})
local function store_first(src)
  local value, unused
  value = not src.x
  src.done = value
  return src.next
end
local function store_middle(src, other)
  do
    local unused
    local first, value, last
    value = src.x == other
    src.done = value
    return src.next
  end
end
local function coerce(src, ...)
  local value
  value = src.x and true or false
  return src.last, value
end
local function loop(src)
  for i = 1, 1 do
    local value
    value = src.x and true or false
    return src.last, value
  end
end
store_first(src)
store_middle(src, false)
print(coerce(src, true))
print(loop(src))
