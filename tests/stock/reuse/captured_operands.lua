-- A branch can start its own locals in fewer slots than the previous
-- group. A closure must capture the local below its temporary operand.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(i)
  local value = {}
  held[i] = value
  return value
end
local function make()
  local a, b, c, d = hold(1), hold(2), hold(3), hold(4)
  return a, b
end
local function observe(key)
  collectgarbage()
  print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
end
local function report(...) print(select("#", ...)) end
local function arm(make, src, enabled, report)
  do
    local a, b = make()
    report(a, b)
  end
  if enabled then
    local value
    value = src.x
    report(value)
    return src.after, value
  end
  return src.other
end
local function guarded(make, src, enabled, report)
  do
    local a, b = make()
    report(a, b)
  end
  local value
  value = enabled and src.x
  report(value)
  return src.after, value
end
local function capture(make, src, enabled, report)
  do
    local a, b = make()
    report(a, b)
  end
  if enabled then
    local value
    value = report(enabled)
    local function read() return value end
    return src.after, read()
  end
  return src.other
end
local function iterate(make, src)
  make()
  for i = 1, 2 do
    if i == 2 then
      local value
      value = not src.x
      local function read() return value end
      return src.after, read()
    end
  end
end
local function fallback(make, src)
  make()
  for i = 1, 2 do
    if i == 2 then
      local value
      value = src.x or src.y
      local function read() return value end
      return src.after, read()
    end
  end
end
local function same_width(make, src, enabled, report)
  do
    local a, b, c = make()
    report(a, b, c)
  end
  if enabled then
    local first, last, unused
    local function read() return last end
    first = false
    report(first, last, unused)
    return src.after, read()
  end
  return src.other
end
local function early_return(make, src, enabled)
  make()
  if enabled then
    local a, b = make()
    return src.after, a, b
  end
  local value = src.x
  local function read() return value end
  return src.after, read()
end
local function shared_slot(make, src, enabled, report)
  do
    local a, b = make()
    report(a, b)
  end
  if enabled then
    local result = make()
    return src.first, result
  else
    local value
    local function read() return value end
    value = src.x
    return src.after, read()
  end
end
local function shorter(make, src, enabled, report)
  do
    local a, b, c, d = make()
    report(b)
  end
  if not enabled then
    return src.other
  else
    local value
    local function read() return value end
    value = src.x
    return src.after, read()
  end
end
local function staged(make, src, enabled, report)
  do
    local a, b, c = src.x, src.x, src.x
    report(c, b, a)
  end
  local value = not src.x
  local function read() return value end
  return src.after, read()
end
for _, flag in ipairs({ false, true }) do
  local src = setmetatable({}, { __index = function(_, key)
    observe(key)
    return flag
  end })
  for _, run in ipairs({ arm, guarded, capture, iterate, fallback, same_width, shorter, staged }) do
    print(run(make, src, flag, report))
  end
  report(early_return(make, src, flag))
  report(shared_slot(make, src, flag, report))
end
