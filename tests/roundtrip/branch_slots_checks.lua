assert(TryPaths("stone!") == "stone")
assert(TryPaths("twotone") == "twotone")
assert(TryPaths("two!") == "two" and TryPaths("none here" .. "two") == "none")
assert(TryPaths("zero") == nil)
assert(Strip("plain#note") == "plain")
local left, right = Strip("=a=b")
assert(left == "=a" and right == "b")
local posted, waited = false, false
local lock = {
  wait = function() waited = true return false, "busy" end,
  post = function() posted = true end
}
local function run(key)
  if key == "new" then return lock end
  if key == "task" then return 10, 11 end
  assert(key == "waiting")
end
local function needs() return "later" end
local ok, message = Wait(needs, lock, run)
assert(ok == nil and message == "busy" and waited)
local x, y = Wait(needs, nil, run)
assert(posted and x == 10 and y == 11)
posted = false
assert(Wait(function() return "ready" end, lock, run) == 10 and not posted)
local items = { { a = 2 }, { b = 3 }, { c = 4 } }
local a, b, c, count = ReadUntil(function() return table.remove(items, 1) end)
assert(a == 2 and b == 3 and c == 4 and count == 2)
local data = { 9, 8, check = function() return true end }
local read = Choose(false, data, function(n) return n + 1, n + 2, n + 3 end)
Choose(true, data)
local n, p, q, r = read()
assert(data[2] == 2 and n == 9 and p == 10 and q == 11 and r == 12)
local t = {
  extra = "value", name = "first", map = { a = { n = 7 } },
  next = function() return "a" end,
  other = function() return "b" end,
  select = function(_, opt) assert(opt.key == "b") return "a" end
}
local function receive(args, fn) return fn end
local first = SelectTask(t, function() return true end, receive)
local second = SelectTask(t, function() return false end, receive)
t[1] = 1
local third = SelectTask(t, nil, receive)
t.extra = nil
local u, v, w = second()
assert(u == 1 and v == 7 and w == "value")
assert(first() == 7 and third() == "first")
