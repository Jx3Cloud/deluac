-- Removing an unread argument copy moves every later call down one
-- register. The caller can still observe that shift after spill returns.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(i)
  local value = {}
  held[i] = value
  return value
end
local function spill(arg)
  local unused = arg
  local a = hold(1)
  local b = hold(2)
  local c = hold(3)
  local d = hold(4)
  local e = hold(5)
end
local function observe(spill, row)
  spill(true)
  return row.x, 1, 2, 3, 4
end
observe(spill, setmetatable({}, {
  __index = function()
    collectgarbage()
    print(held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil, held[5] ~= nil)
  end
}))
