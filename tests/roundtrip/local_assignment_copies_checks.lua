local map = {}
put(map, "x", nil)
assert(map.bucket == nil)
put(map, "x", 2)
put(map, "y", 5)
assert(map.bucket.x == 2 and map.bucket.y == 5)
storePair(map, "7:13")
storePair(map, "skip")
assert(map[7] == 13 and map["7"] == nil)
local a, b, c, d = options({b = 8, d = 9})
assert(a == 1 and b == 8 and c == 3 and d == 9)
local rows = {
  {k = "a", score = 4, rate = 0.5},
  {k = "b", score = -3}
}
assert(choose(rows, "a") == rows[2])
assert(choose(rows, "b") == rows[1])
local total = score(rows, function(t) return t.rate end)
assert(total == 9)
local fn = make("12")
assert(fn() == 12 and make("", fn) == fn)
assert(wrap(17)() == "[17]" and wrap(false) == nil)
