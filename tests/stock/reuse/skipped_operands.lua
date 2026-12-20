-- A jump can bypass a whole operand, including a call which sets
-- the frame height. The result must still replace the previous
-- value in its own slot before __newindex or __index runs.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(i)
  local x = {}
  held[i] = x
  return x
end
local function spill()
  local a, b, c, d = hold(1), hold(2), hold(3), hold(4)
end
local function mark(key, value)
  collectgarbage()
  print(key, value, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
end
local data = setmetatable({}, {
  __index = function(_, key)
    mark(key)
    if key == "enabled" then return true end
    return false
  end,
  __newindex = function(_, key, value)
    mark(key, value)
  end
})
local function skipped() error("unexpected fallback") end
local function store(spill, src, enabled, skip, ...)
  spill()
  local saved = src.enabled
  src.out = not ((enabled or ...) and false and true) or src.missing
  return src.last
end
local function assign(spill, src, enabled, skip, ...)
  spill()
  src.out = not ((enabled and ...) or true or false) and (src.missing or enabled)
  return src.last
end
local function compare(spill, src, enabled, skip, ...)
  spill()
  local saved = src.enabled
  return not (enabled and false) or skip() == src.missing
end
local function fallback(spill, src, enabled, skip, ...)
  spill()
  local saved = src.enabled
  return not ((enabled and src.enabled) or true or false) and (src.missing and skip(enabled))
end
local function constant(spill, src, enabled, skip, ...)
  spill()
  local saved = src.enabled
  src.out = false and true or nil
  return src.last
end
local function update(spill, src, enabled, skip, ...)
  spill()
  local saved = src.enabled
  local value = false and true or false
  src.out = value
  value = src.missing
  return src.last
end
local function argument(spill, src, enabled, skip, ...)
  spill()
  local saved = src.enabled
  mark(false and false or enabled)
  return src.last
end
local function observed(spill, src, enabled, skip, ...)
  spill()
  local saved = src.enabled
  return false and true or src.last
end
local function choice(spill, src, enabled, skip, ...)
  spill()
  mark(not ((enabled or src.enabled) and false) or src.last)
  return src.last
end
local function inverted(spill, src, enabled, skip, ...)
  spill()
  local saved = src.enabled
  mark(not ((not enabled) or true) and enabled)
  return src.last
end
for _, run in ipairs({
  store, assign, compare, fallback, constant, update, argument, observed, choice, inverted
}) do
  print(run(spill, data, true, skipped, 3))
  print(run(spill, data, nil, skipped, false))
end
