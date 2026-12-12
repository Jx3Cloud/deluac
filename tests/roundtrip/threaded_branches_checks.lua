local count = 0
local function read()
  count = count + 1
  if count == 1 then return { value = 9 } end
  if count == 2 then return nil, "end" end
  assert(count == 3)
end
local problem
local function warn(value) problem = value end
local values = Drain(read, warn)
assert(#values == 1 and values[1] == 9 and problem == "end")
assert(#Drain(read, warn) == 0 and count == 3)
local rows = { { z = 3 }, { x = 1 }, { y = 2 } }
local x, y, z = Accumulate(function() return table.remove(rows, 1) end)
assert(x == 1 and y == 2 and z == 3)
local total = 0
local function add(n)
  total = total + n
  return n < 0
end
assert(Traverse({ 1, 2, 5, -1 }, add) == 4 and total == 4)
assert(Traverse({ 3 }, add) == 2 and total == 7)
local function gather(enabled)
  local items = { { value = "a" }, { value = "b", valid = true } }
  return Gather(function() return table.remove(items, 1) end, enabled)
end
local filtered, full = gather(false), gather(true)
assert(#filtered == 1 and filtered[1] == "b")
assert(#full == 2 and full[1] == "a" and full[2] == "b")
local out = Accept({}, function() return nil, "queue" end)
assert(out.item == nil and out.message == "empty queue")
Accept(out, function() return 42, "ok" end)
assert(out.item == 42 and out.message == "data ok")

local calls = 0
local function poll()
  calls = calls + 1
  if calls == 1 then return 17 end
  if calls == 2 then return nil, "waiting" end
  assert(calls == 3)
  return nil, "done"
end
local seen, checks = 0, 0
CheckQueue(poll, function() checks = checks + 1 return false end,
  function(item) seen = item end)
assert(seen == 17 and calls == 3 and checks == 1)
