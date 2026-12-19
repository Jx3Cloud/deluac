-- A tail call sets the frame size, even on the path that returns early.
-- A lookup in the preceding test sees the references left by spill.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function make(i)
  local entry = {}
  held[i] = entry
  return entry
end
local function spill()
  local a, b, c, d, e, f, g, h = make(1), make(2), make(3), make(4),
    make(5), make(6), make(7), make(8)
end
local function report(value)
  return value
end
local src = setmetatable({ report = report }, {
  __index = function(_, key)
    collectgarbage()
    for i = 1, 8 do print(key, i, held[i] ~= nil) end
    return true
  end,
})
local function check(spill, src, yes, report)
  spill()
  local ok = report(src.z)
  if not ok then return end
  if yes then report(yes, yes) end
end
local function produce()
  return make(1)
end
-- A comparison overwrites the object. A direct test leaves it live.
local function compare(src, produce, answer)
  local found = produce() ~= nil
  if found then answer = src.field end
  return answer
end
-- In this case the stored value must survive the argument lookup.
local function retain(src, produce, consume)
  local found = produce()
  if not found then return end
  consume(src.value)
end
local function inverted(src, produce, report, yes)
  local missing = not produce()
  if not missing then
    if yes then report(yes, src.negated) end
  end
  return yes
end
local function plain(spill, src, yes, report)
  spill()
  local ok = report(src.x)
  if ok then return yes end
  return report(yes)
end
local function method(spill, src, yes, report)
  spill()
  local ok = report(src.y)
  if ok then return yes end
  return src:report(yes)
end
print(plain(spill, src, 1, report))
print(method(spill, src, 2, report))
check(spill, src, 3, report)
print(compare(src, produce, 4))
retain(src, produce, report)
print(inverted(src, produce, report, true))
