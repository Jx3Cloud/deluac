-- A copied or tested update must first replace the old local.
-- A direct return also fixes the size of the frame seen by a lookup.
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
local function copy(produce, src, flag)
  local item = produce()
  item = nil
  flag = item
  item = src.next
  return flag
end
local function field(produce, src, flag)
  local item = produce()
  item = src.first
  flag = item
  item = src.next
  return flag ~= nil
end
local function invert(produce, src, flag)
  local item = produce()
  item = produce()
  item = not item
  return src.last, flag
end
local function guard(produce, src, flag)
  local item = produce()
  item = produce()
  if item then item = 1 end
  return src.last, flag
end
local function exit(spill, src, flag)
  spill()
  local item = src.first
  item = nil
  if flag then return item end
  item = 1
  return item
end
local function lookup(spill, src, flag)
  spill()
  local item = src.first
  item = false
  if flag then return item end
  item = src.next
  return item
end
local function select_value(spill, src, flag)
  spill()
  local item = src.first
  item = flag and 1 or 2
  return item
end
local function negated(spill, src, flag)
  spill()
  local item = not flag and 1 or 2
  return src.next
end
local function update_flag(flag)
  local item = false
  item = item and flag
  return item
end
copy(produce, src, true)
field(produce, src, true)
invert(produce, src, true)
guard(produce, src, true)
exit(spill, src, true)
exit(spill, src, false)
lookup(spill, src, false)
select_value(spill, src, false)
negated(spill, src, true)
negated(spill, src, false)
assert(update_flag(true) == false)
