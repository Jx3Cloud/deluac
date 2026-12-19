-- The comparison needs the value of its operand. The write only
-- occurs when the surrounding guard actually reaches it.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local value = {}
  held[n] = value
  return value
end
local function spill()
  local a, b, c, d = hold(1), hold(2), hold(3), hold(4)
end
local function compare(spill, src, enabled, report, ...)
  spill()
  local result
  if (not enabled) == true then result = "off" else result = "on" end
  return src.last, result
end
local function choose(spill, src, enabled, report, ...)
  spill()
  if (not (enabled or src.x)) == true then report(1) end
  return src.last
end
local function joined(spill, src, enabled, report, ...)
  spill()
  local result
  if (not (enabled and ...)) == true then result = 1 else result = 2 end
  return src.last, result
end
local function skip(spill, src, enabled, report, ...)
  spill()
  local unused
  if enabled or (not (enabled or src.x)) == true then end
  return src.last
end
local function unused(spill, src, enabled, report, ...)
  spill()
  local reserved
  if (not src.x) == true then end
  return src.last
end
for _, flag in ipairs({ false, true }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil, held[5] ~= nil)
    if key == "x" and flag then return hold(5) end
    return false
  end })
  for _, run in ipairs({ compare, choose, joined, skip, unused }) do
    print(run(spill, src, flag, print, true))
    print(run(spill, src, not flag, print, false))
  end
end
