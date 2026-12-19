-- Returning an iteration local outside the loop can make Lua reserve
-- extra slots before a call. A lookup can also see the value of a
-- tested local below an intervening assignment.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function make(i)
  local value = {}
  held[i] = value
  return value
end
local function spill()
  local a, b, c, d, e, f = make(1), make(2), make(3), make(4), make(5), make(6)
end
local src = setmetatable({}, {
  __index = function(_, key)
    collectgarbage()
    for i = 1, 8 do print(key, i, held[i] ~= nil) end
    if key == "item" then return make(7) end
    return 8
  end
})
local function pair(k, v) return k, v end
local function each(spill, src, skip, read)
  spill()
  if skip then read(skip) end
  local n = 0
  while true do
    local i, v = read(n, src.item)
    n = n + 1
    if n == 1 and v then read(i)
    else return v end
  end
end
local function field(src)
  local item = src.item
  if not item then return end
  local n = 0
  return n, src.done
end
local function guard(make, src)
  local item = make(8)
  if not item then return end
  local n = 0
  while true do
    local v = src.item
    n = n + 1
    if not v or n == 2 then return src.done end
  end
end
print(each(spill, src, false, pair) ~= nil)
print(field(src))
print(guard(make, src))
