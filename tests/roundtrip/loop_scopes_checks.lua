local seen = {}
local function save(v) seen[#seen + 1] = v end

local state = {first = "a", second = "b", active = true, current = 0}
function state:ready()
  self.current = self.current + 1
  assert(self.current < 4)
  return self.current <= 2
end
drain(state, save)
assert(table.concat(seen, ",") == "a,b,1,2")
state.active = false
drain(state, save)
assert(state.current == 3 and #seen == 6)

local calls = 0
function state:finished(limit)
  calls = calls + 1
  return self.current >= limit
end
state.limit = 5
assert(poll(state, function(s)
  s.current = s.current + 1
  assert(s.current <= 5)
  s.active = true
  s.limit = 0
end) == 5)
assert(calls == 2)

seen, calls = {}, 0
state.current = 0
function state:finished(item)
  calls = calls + 1
  self.done = item >= 4
  return item % 2 == 0
end
function state:next()
  self.current = self.current + 1
  assert(self.current <= 4)
  return self.current
end
checkpoints(state, save, function() return state:next() end)
assert(calls == 3 and #seen == 4)
for i, get in ipairs(seen) do assert(get() == i) end

seen, calls = {}, 0
state.initial, state.final, state.label, state.current = "before", "after", "tick", 0
collect(2, state, save)
assert(#seen == 6 and calls == 4)
for i, expected in ipairs({"tick", 1, 2, "tick", 3, 4}) do
  if expected == "tick" then
    assert(seen[i] == expected)
  else
    local previous, item = seen[i]()
    assert(previous == "after" and item == expected)
  end
end

local row = {a = 1, b = 2}
update(row, "b", 2)
assert(row.read() == row and row.first == 2 and row.last == 1)
row.stopped, row.name = true, "first"
update(row, "missing", 3)
assert(row.first == 2 and row.last == 1)
local order = 0
clear(row, function(b, a)
  if order == 0 then
    assert(a == 1 and b == 2 and row.first == nil)
    row.first = 7
  else
    assert(b == nil and a == nil and row.first == nil)
  end
  order = order + 1
end, "b")
assert(order == 2)
