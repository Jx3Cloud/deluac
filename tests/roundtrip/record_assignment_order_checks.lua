assert(choose_field({value = 8}, true) == 8)
assert(choose_field({}, false) == nil)
local stats = pack_stats({amount = {total = 45, units = 5}})
assert(stats.metrics.total == 45 and stats.metrics.units == 5)
local trace = {}
local row = setmetatable({}, {
  __index = function(_, key)
    table.insert(trace, key)
    if key == "second" then return 4 end
  end,
  __newindex = function(t, key, value)
    table.insert(trace, "+" .. key)
    rawset(t, key, value)
  end
})
copy_defaults(row, row)
assert(table.concat(trace, ",") == "first,second,+second,+first")
assert(row.first == 1 and row.second == 4)
local flags = {name = "leaf", tag = "hide"}
copy_flags(flags)
assert(flags.has_name and not flags.visible)
local handlers, original = build_handlers({open = "a", close = "b"}, 7)
assert(handlers.a() == 7 and handlers.b() == 8 and original() == handlers.a)
local record = make_record({hidden = true, count = 13})
assert(record.count == 13)
assert(make_record({hidden = false, count = 6}).count == 6)
