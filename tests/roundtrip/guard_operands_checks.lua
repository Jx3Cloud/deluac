local row = { name = "blue", read = function() return "x", 2 end }
rewrite(row)
assert(row.first == "changed" and row.last == 2)
row.read = function() return "y", 3 end
rewrite(row)
assert(row.first == "y" and row.last == 3)
row.resolve = function(name) return name .. "!" end
assert(choose(row)[1] == "blue!")
row.resolve = function() error("missing") end
assert(choose(row)[1] == "blue")
row.resolve = function() return false end
assert(choose(row)[1] == false)
local preset = {}
assert(choose(row, preset) == preset)

local read = make_reader(function(key)
  if not key then return 1, "skip" end
  return key + 0.5, "done"
end)
local key, value = read()
assert(key == 1.5 and value == "done")

local visits = 0
local it = {}
function it:first() return 1 end
function it:more(n) return n < 3 end
function it:seen(n, opts)
  visits = visits + 1
  return opts.key == n
end
function it:next() return visits + 1 end
assert(advance(it, 2) == 2 and visits == 2)
visits = 0
assert(advance(it, 4) == nil and visits == 2)
