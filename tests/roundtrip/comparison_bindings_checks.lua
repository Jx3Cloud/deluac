local queue = {1, 3, 6}
function queue:peek() return self[1] end
function queue:pop() return table.remove(self, 1) end
consume(queue, 6)
assert(queue.last == 3 and queue:peek() == 6)
consume(queue, 10)
assert(queue.last == 6 and #queue == 0)
assert(select_label({active = true, kind = "hot"}) == "+hot")
assert(select_label({active = true, kind = "none"}) == "-none")
local row = {data = {name = "key", id = 9}}
choose_value(row)
assert(row.data == "key")
row.data = {id = 7}
choose_value(row)
assert(row.data == 7)
assert(compare_size({0, 2}) == "big")
assert(compare_size({0, 0}) == "small")
assert(switch({disabled = true}) == "skip")
assert(switch({hidden = true}) == "skip" and switch({}) == "ok")
assert(total({{2, 6}, {false, 5}}) == 7)
assert(retrieve(function() return nil, "failed" end, error) == "failed")
assert(retrieve(function() return 11 end, tostring) == "11")
local calls = 0
local actions = {
  choice = "first",
  select = function(key) return key end,
  merge = function(pending, value)
    calls = calls + 1
    assert(calls <= 1)
    pending[1] = value
  end
}
local seen = walk({first = actions}, actions)
assert(seen.first and calls == 1)
assert(next(walk({}, actions)) == nil)
local a, b = choose_bounds(5, true)
assert(a == 1 and b == 0)
a, b = choose_bounds(4, false)
assert(a == 0 and b == 1)
local steps = 0
local scan = get_match(function() return steps == 2, steps end, function()
  steps = steps + 1
  assert(steps <= 2)
end)
assert(scan() == 2)
assert(get_match(function() return false, 9 end, nil)() == 9)
