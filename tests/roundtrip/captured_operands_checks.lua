local row = { meta = { key = 3 }, left = 5, right = 6 }
forget(row)
assert(row.seen)
assert(clear(row) == 1 and next(row.left) == nil and next(row.right) == nil)
assert(row.left ~= row.right)
local pair, count = exchange(1, 2)
assert(count == 2 and pair[1] == "b" and pair[2] == "a")
register({})
assert(latest().name == "cold")
register({ name = "hot" })
assert(latest().name == "hot")
local copied = mirror({ 1, 2, false, 4 })
assert(#copied == 2 and copied[1] == 1 and copied[2] == 2)
local saved
local function publish(f) saved = f end
make_reader({ from = "abc" }, publish)
assert(saved() == "abc")
make_reader({ to = "def" }, publish)
assert(saved() == "def")
make_reader({ backup = 123 }, publish)
assert(saved() == 123)
local n = 0
local out = append_available(function() return n < 3 end, function()
  n = n + 1
  return n * n
end)
assert(#out == 3 and out[1] == 1 and out[3] == 9)
