-- A callback can observe slots above the local holding a result.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function make(i)
  local item = {}
  held[i] = item
  return item
end
local function spill()
  local a, b, c, d = make(1), make(2), make(3), make(4)
end
local function produce()
  local x, y = make(5), make(6)
  return x, y
end
local src = setmetatable({}, {
  __index = function(_, key)
    collectgarbage()
    for i = 1, 6 do print(key, i, held[i] ~= nil) end
    return make(7)
  end,
})
-- Another local can occupy the gap between the updated value and
-- the next call. It must stay live even after its last explicit read.
local function report()
  collectgarbage()
  print("call", held[5] ~= nil, held[6] ~= nil, held[7] ~= nil)
end
local function sibling(produce, src, flag, report)
  local item = produce()
  local saved = src.first
  report(saved)
  item = nil
  flag = item
  item = flag
  report(item)
  return item
end
local function before_lookup(produce, src, flag, report)
  local item = produce()
  local saved = src.first
  report(saved)
  item = nil
  flag = item
  item = src.next
  return item
end
-- A final lookup can be the first observer of the caller's top slot.
local function returned(spill, src, flag)
  spill()
  local item = flag
  if flag then return item end
  item = src.next
  return item
end
local function branch(spill, src, flag)
  spill()
  local item = flag
  if flag then item = src.first else item = 1 end
  if flag then return item end
  item = 1
  return item
end
local function coerce(produce, src, flag, report)
  local item = produce()
  local saved = src.first
  report(saved)
  item = 1
  flag = item and true or false
  item = flag
  report(item)
  return item
end
-- A value read by a conditional assignment stays below the operand
-- of the next lookup even when its last read is in the skipped arm.
local function copied(spill, src, flag)
  spill()
  local item = flag
  if flag then flag = item end
  item = src.next or 1
  return item
end
local function fallback(spill, src, flag)
  spill()
  local item = flag
  if flag then item = 1 end
  if item then return item end
  item = flag or src.next
  return item
end
local function fallback_call(spill, src, flag, produce)
  spill()
  local saved = src.first
  local item = flag
  if item then return item end
  item = produce()
  return item
end
local function update_result(spill, src, produce)
  spill()
  local saved = src.first
  local item = produce()
  item = 1
  return item
end
local function same_result(spill, src, flag)
  spill()
  local saved = src.first
  local item = flag
  item = flag
  if item then return item end
  item = flag
  return item
end
sibling(produce, src, true, report)
before_lookup(produce, src, true, report)
returned(spill, src, false)
branch(spill, src, true)
branch(spill, src, false)
coerce(produce, src, true, report)
copied(spill, src, false)
fallback(spill, src, false)
fallback_call(spill, src, false, produce)
update_result(spill, src, produce)
same_result(spill, src, false)
-- The final choice reuses the slots where Lua saved the first
-- two operands. A second write to a must keep its place in the group.
local function spill_group()
  local a, b, c, d, e, f = make(1), make(2), make(3), make(4), make(5), make(6)
end
local function repeated(spill, src, flag)
  spill()
  local saved = src.first
  local a, b = flag, src
  b, a, a = flag, a, b
  return a or b
end
local function compared(spill, src, flag)
  spill()
  local saved = src.first
  local a, b = flag, src
  b, a, a = flag, a, b
  return a == b and flag
end
assert(repeated(spill_group, src, false) == false)
assert(compared(spill_group, src, true) == true)
-- Materializing a literal at the top of the loop frame can make a
-- temporary from spill visible to the earlier __index callback.
local function search(spill, src, flag)
  local result = nil
  for i = 1, 2 do
    spill()
    local old = src.first
    if flag then result = false break end
  end
  return result
end
assert(search(spill, src, true) == false)
assert(search(spill, src, false) == nil)
-- A generic iterator's closing method can observe the lifetime
-- of the values it yielded, including the unused second result.
local function cursor()
  local function next_row(_, previous)
    if previous == nil then return 1, make(5) end
  end
  local close = setmetatable({}, {
    __close = function()
      collectgarbage()
      print("close", held[5] ~= nil)
    end,
  })
  return next_row, nil, nil, close
end
local function first_key(begin, accept)
  local found
  for key, value in begin() do
    if accept then found = key break end
  end
  return found
end
assert(first_key(cursor, true) == 1)
assert(first_key(cursor, false) == nil)
