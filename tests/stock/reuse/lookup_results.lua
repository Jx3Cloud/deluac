-- A lookup used by an operator can leave its result above the local
-- even after the operator has written a boolean into the lower slot.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function keep(i)
  local t = {}
  held[i] = t
  return t
end
local function make()
  local a, b, c, d = keep(1), keep(2), keep(3), keep(4)
  return a, b, c
end
local function check(_, key)
  collectgarbage()
  print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
  if key == "x" then return keep(1) end
end
local function inverted(src)
  local value
  value = not src.x
  return src.last, value
end
local function compare(src, enabled)
  local value
  value = src.x == enabled
  return src.last, value
end
local function chosen(src)
  local value
  value = src.x and 42
  return src.last, value
end
local function in_loop(src)
  for i = 1, 2 do
    if i == 2 then
      local value
      value = not src.x
      return src.last, value
    end
  end
end
local function constructed(src, enabled, other)
  local value
  value = { src.x, other() }
  if enabled then value = 1 end
  return src.last, value
end
local function sibling(src, enabled, other)
  local old = other()
  if enabled then
    local value
    value = other()
    local last = other()
    return last, value
  end
  return src.next
end
local src = setmetatable({}, { __index = check })
for _, enabled in ipairs({ false, true }) do
  for _, run in ipairs({ inverted, compare, chosen, in_loop, constructed, sibling }) do
    local left, right = run(src, enabled, make)
    print(type(left), type(right))
  end
end
