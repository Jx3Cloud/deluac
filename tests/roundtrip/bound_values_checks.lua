assert(display({path = "a", line = 4}).title == "a:4")
assert(display({title = "b"}).title == "b")
local opts = {rules = {[4] = true}}
assert(blocked(opts, 4, 1) == 4)
assert(blocked(opts, 6, 1) == false and blocked(opts, 6, 2) == 6)
local advance = counter(3, function() return 2 end)
assert(advance() == 6 and advance() == 12)
local queue = {active = true}
function queue:read() return "done", 9 end
function queue:finish(v) return v end
assert(receiver({stop = "done"})(queue) == 9 and not queue.active)
assert(label(7)(3) == "777" and label("x")(2) == "[x][x]")
local function make(tag)
  return {id = 45, with = function(_, arg) return tag .. arg.size end}
end
local row = update(make, true)
assert(row.tag == "45" and row.selected == "453")
local fn, second = factory(function() return function() return 5 end end)
assert(fn() == 5 and second(7) == 9)
local fallback = factory(function() error("missing") end)
assert(fallback() == 0)
