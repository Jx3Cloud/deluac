local update, hits
local function watch(f) update, hits = f, 0 end
local key = setmetatable({}, {__index = function(_, field)
  hits = hits + 1
  if field == "max" then
    update(9)
    return 9
  end
  update({x = "changed"})
  return "x"
end})
assert(Lookup({}, key, true, watch) and hits == 0)
assert(Lookup({}, key, false, watch) and hits == 1)
assert(Compare(0, key, false, watch) == "same" and hits == 1)
assert(Choose({}, key, "fallback", watch) == "changed" and hits == 2)
assert(Choose({}, {}, "fallback", watch) == "fallback" and hits == 0)
local out = Register({value = 8})
assert(out.initial(4) == 5 and out.zero() == 0)
assert(out.sum(5) == 15 and out.factorial(5) == 120)
local count = Remember(out, "tick")
local name, ticks = out.tick()
assert(name == "tick" and ticks == 1 and count(3) == 8)
assert(select(2, out.tick()) == 2)
local function identity(x) return x end
assert(MakeSum(identity, true) == 10 and MakeSum(identity, false) == nil)
assert(Delayed({}).start(3) == "done")
local late = Declare({initial = true}, function() return 42 end)
assert(late.initial == nil and late.f(2) == 42)
local methods, info = Create(function() return {fetch = function() return 12 end} end)
assert(methods.read() == 12 and info.name == "example")
local first, last = CreateWithLoads(function(k)
  if k == "one" then return {a = 7} end
  return {key = "a"}
end)
assert(first.key == "a" and last == 7)
