local calls = 0
notify(function(value, err)
  assert(value == 3 and err == "bad")
  calls = calls + 1
end, "bad", { value = 3 })
notify(nil, nil, {})
visit({ function(flag, message)
  assert(flag == true and message == "pending")
  calls = calls + 1
end }, true)
assert(calls == 2)

local function exercise_loop(run_loop)
  local stream = { n = 0 }
  function stream:read()
    self.n = self.n + 1
    if self.n < 4 then return self.n end
  end
  function stream:close() error("unexpected close") end
  local sink = { n = 0 }
  function sink:put(value)
    self.n = self.n + 1
    return value < 2
  end
  assert(run_loop(stream, sink) == false)
  assert(stream.n == 4 and sink.n == 2)
end
exercise_loop(run)
exercise_loop(run_if)

local function exercise_map(transform)
  local list = { 4, 9 }
  local count = 0
  local result = transform(list, function()
    count = count + 1
    return false
  end)
  assert(not result and count == 1)
  assert(list[1]() == 4 and list[2]() == 9)
end
exercise_map(map)
exercise_map(map_if)

Shared = {}
local obj = { x = 4, calc = function(t) return t.x * 2 end }
function obj:finish()
  assert(Shared.a == 3 and Shared.b and Shared.c == 8)
end
assert(clear(obj, true).label == "x")
assert(Shared.a == nil and Shared.b == nil and Shared.c == 0)
local add = track("skip")
local a, b, c = {}, { name = "skip" }, { name = "ok" }
add(a, true)
add(b, true)
add(c, true)
local first, last, chosen = add({}, false)
assert(first == a and last == c and chosen == c)
