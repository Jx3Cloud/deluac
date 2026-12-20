-- Reused slots can be the first operand of a new initializer
-- or an update to a local declared below a neighboring binding.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(i)
  local value = {}
  held[i] = value
  return value
end
local function spill()
  local a, b, c, d = hold(1), hold(2), hold(3), hold(4)
end
local function results()
  local a, b, c = hold(1), hold(2), hold(3)
  return a, b, c
end
local function mark(key, value)
  collectgarbage()
  print(key, value, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
end
local data = setmetatable({}, {
  __index = function(_, key)
    mark(key)
    return true
  end,
  __newindex = function(_, key, value)
    mark(key, value)
  end
})
local function skipped() error("unexpected operand") end
local function new_binding(spill, src)
  spill()
  do
    local a = src.x
    local b = src.q
    local c = src.last
  end
  local value = false and true or false
  src.out = value
  return src.last
end
local function skip_call(spill, src, skipped)
  spill()
  do
    local a = src.x
    local b = src.q
  end
  local value = true or skipped()
  src.out = value
  return src.last
end
local function skip_nil(spill, src, skipped)
  spill()
  do
    local a = src.x
    local b = src.q
  end
  local value = nil and skipped()
  src.out = value
  return src.last
end
local function lookup(spill, src)
  spill()
  do
    local a = src.x
    local b = src.q
  end
  local value = (true or false) and src.x
  src.out = value
  return src.last
end
local function update(results, src, mark)
  do
    local a, b, c = results()
  end
  local t = src.x
  local u = src.q
  t = false
  t = (t and false) or false
  mark(src.x)
  return t
end
local function update_earlier(spill, src, skipped)
  spill()
  do
    local a = src.x
    local b = src.q
    local c = src.last
  end
  local t = src.x
  local u = src.q
  t = true
  t = t or false and skipped()
  src.out = t
  return src.last
end
local function update_fallback(spill, src, skipped)
  spill()
  do
    local a = src.x
    local b = src.q
    local c = src.last
  end
  local t = src.x
  local u = src.q
  t = true
  t = t and true or skipped()
  src.out = t
  return src.last
end
local function nested_test(spill, src)
  spill()
  local t = src.x
  local u = src.q
  t = false
  t = t or nil and true
  src.out = t
  return src.last
end
local function compare(spill, src)
  spill()
  do
    local a = src.x
    local b = src.q
  end
  local value = nil and src.x == src.q
  src.out = value
  return src.last
end
local function update_comparison(spill, src, expected)
  spill()
  do
    local a = src.x
    local b = src.q
  end
  local value = src.x
  value = nil
  value = value and expected == src.x
  src.out = value
  return src.last
end
local function unused_fallback(spill, src, skipped)
  spill()
  local a = src.x
  local value = false and skipped() or src.q
  return src.last
end
local function tested_fallback(spill, src, skipped)
  spill()
  local value = false and skipped() == src.x or src.q
  src.out = value
  return src.last
end
local function local_fallback(results, src, input)
  do
    local a, b, c = results()
  end
  local value = false and input or false
  src.out = value
  return src.last
end
-- An unconditional jump can skip a whole guard. A new declaration
-- can end in its arm or remain in use after the jump.
local function local_in_arm(results, src, test, check)
  do
    local a, b, c = results()
  end
  if true or not test then
    local value = check(test)
  end
  return src.last
end
local function tested_local(spill, src, skipped)
  spill()
  if true or not not skipped() then
    local value = false
  end
  return src.last
end
local function skipped_guard(spill, src, skipped)
  spill()
  local value = src.x
  if true or not (src.x and skipped()) then
    value = false
  end
  src.out = value
  return src.last
end
local function result_after_arm(results, src, test, check)
  do
    local a, b, c = results()
  end
  local value = false and (test and src.x) or check(test)
  return src.last
end
local function skipped_comparison(spill, src, skipped, check)
  spill()
  local value = false and skipped() == src.x or check(true)
  src.out = value
  return src.last
end
-- In Lua 5.1.2, dropping the last test here can return the
-- original operand instead of the boolean selected by "not".
local function negated(spill, src, x)
  spill()
  local value = not (((x and x) or nil) and true) or src.last
  return src.last, value
end
print(new_binding(spill, data))
print(skip_call(spill, data, skipped))
print(skip_nil(spill, data, skipped))
print(lookup(spill, data))
print(update(results, data, mark))
print(update_earlier(spill, data, skipped))
print(update_fallback(spill, data, skipped))
print(nested_test(spill, data))
print(compare(spill, data))
print(update_comparison(spill, data, true))
print(unused_fallback(spill, data, skipped))
print(tested_fallback(spill, data, skipped))
print(local_fallback(results, data, 0))
print(negated(spill, data, nil))
print(negated(spill, data, false))
print(negated(spill, data, 0))
print(local_in_arm(results, data, true, mark))
print(tested_local(spill, data, skipped))
print(skipped_guard(spill, data, skipped))
print(result_after_arm(results, data, true, mark))
print(skipped_comparison(spill, data, skipped, mark))
-- A jump at the end of a test does not erase a leading write.
local function trailing_jump(src)
  do
    local a = src.x
    local b = src.q
  end
  local t = src.x
  local u = src.q
  t = true
  t = (t or false) and src.x
  src.out = t
  return src.last
end
local watched = setmetatable({}, {
  __index = function(_, key)
    mark(key)
    if key == "x" then return hold(1) end
    return true
  end
})
print(trailing_jump(watched))
