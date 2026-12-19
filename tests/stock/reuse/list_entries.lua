-- Check the values still visible to lookups while Lua prepares the
-- list. A vararg helper would add another call and change the frame.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function make(i)
  local t = {}
  held[i] = t
  return t
end
local function spill()
  local a, b, c, d, e, f, g, h = make(1), make(2), make(3), make(4),
    make(5), make(6), make(7), make(8)
end
local src = setmetatable({}, {
  __index = function(_, key)
    collectgarbage()
    for i = 1, 8 do print(key, i, held[i] ~= nil) end
    return false
  end,
  __newindex = function(_, key, value)
    collectgarbage()
    print(key, value[1], value[2], value.tag, value[4])
    for i = 1, 8 do print(i, held[i] ~= nil) end
  end
})
local function plain(spill, src, item)
  spill()
  return {src.first or false, src.second and nil or item}
end
local function put(spill, src, item, ...)
  spill()
  src.out = {src.first or 0, item and nil or item, tag = src.kind, ...}
end
print(plain(spill, src, 9)[2])
put(spill, src, 8, nil, false)
