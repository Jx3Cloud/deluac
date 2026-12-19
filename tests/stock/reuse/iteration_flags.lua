-- An iteration flag can become a guard. Its slot still separates
-- earlier call temporaries from a lookup in the next iteration.
collectgarbage("stop")
local weak = setmetatable({}, { __mode = "v" })
local function value(i)
  local t = {}
  weak[i] = t
  return t
end
local function spill()
  local a, b, c, d, e, f, g, h, i, j = value(1), value(2), value(3),
    value(4), value(5), value(6), value(7), value(8), value(9), value(10)
end
local src = setmetatable({}, {
  __index = function()
    collectgarbage()
    for i = 1, 10 do print(i, weak[i] ~= nil) end
    return 9
  end
})
local function visit(spill, src, skip, consume)
  spill()
  for i = 1, 2 do
    local keep = false
    repeat
      local item = src.item
      if skip then
        keep = true
        break
      end
      consume(item)
      keep = true
    until true
    if not keep then break end
  end
end
local function after(spill, src, skip, consume)
  spill()
  for i = 1, 2 do
    local keep = false
    if skip then
      keep = true
    else
      consume(i)
      keep = true
    end
    if not keep then break end
  end
  return src.item
end
local function consume(item)
  print(item)
end
visit(spill, src, true, consume)
visit(spill, src, false, consume)
print(after(spill, src, true, consume))
print(after(spill, src, false, consume))
