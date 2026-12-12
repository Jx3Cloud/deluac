local callback = decorate({value = 3})()
assert(callback() == callback)
local f = function() return 9 end
assert(decorate({value = f})() == f)
assert(rename({name = "red"}) == "blue")
assert(rename({name = "green"}) == "white")
assert(rename({name = "amber"}) == "amber")
local state = {record = {count = 0}}
assert(count_label(state) == 1)
assert(count_label(state) == 2)
local calls = 0
local result = table_or_nil(function()
  calls = calls + 1
  return "once"
end)
assert(calls == 1 and result[1][1] == "once")
skip(nil)
assign(state)
assert(type(state.cb) == "function")
assert(collect_names("desk")[1] == "desk")
assert(collect_names(state) == state)
assert(next(collect_names(nil)) == nil)
