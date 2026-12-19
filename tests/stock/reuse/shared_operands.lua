-- A captured local above a clear and a choice with two shared
-- operands both keep the next callback above the original slots.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local value = {}
  held[n] = value
  return value
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function observe(key)
  collectgarbage()
  print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil, held[5] ~= nil)
end
local function captured(spill, src, enabled, report)
  spill()
  local unused, result
  local function read() return result end
  if (not src.x) == report(false) then result = 1 else result = 2 end
  return src.last, read()
end
local function shared(spill, src, enabled, report)
  spill()
  local result = (enabled or (not (enabled or src.x)) == report(false)) and 1 or 2
  return src.last, result
end
local function report(value)
  print("report", value)
  return value
end
for _, flag in ipairs({ false, true }) do
  local src = setmetatable({}, { __index = function(_, key)
    observe(key)
    return flag
  end })
  for _, run in ipairs({ captured, shared }) do
    print(run(spill, src, flag, report))
    print(run(spill, src, not flag, report))
  end
end
