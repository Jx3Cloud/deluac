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

-- Both lookups must run. The second lookup can observe a different value.
for _, initial in ipairs({false, true}) do
  local reads, emitted = 0, {}
  local t = setmetatable({item = "a"}, {
    __index = function(_, key)
      assert(key == "ready")
      reads = reads + 1
      return (reads == 1) == initial
    end,
  })
  show(t, function(value) emitted[#emitted + 1] = value end)
  assert(reads == 2 and #emitted == 2 and emitted[1] == "a")
  assert(emitted[2] == (initial and "a" or t))
end

do
  local trace, reads = {}, 0
  local function log(value) trace[#trace + 1] = tostring(value) end
  local target = setmetatable({}, {
    __newindex = function(_, key, value) log(key) log(value) end,
  })
  local source = setmetatable({}, {
    __index = function(_, key)
      log(key)
      if key == "ready" then
        reads = reads + 1
        return reads % 2 == 0
      end
      if key == "node" then return target end
      if key == "read" then
        return function(_, p) log(p) return false, "extra" end
      end
      return key
    end,
    __newindex = function(_, key, value) log(key) log(value) end,
  })
  publish(source, log, 42)
  assert(table.concat(trace, ",") == "item,ready,out,42,item,ready,out,true")
  for i = 1, 2 do
    trace = {}
    assert(update(source, i) == "more")
    assert(table.concat(trace, ",") == "node,ready,read," .. i .. ",more,x,false")
  end
end

do
  local function pack(...) return { n = select("#", ...), ... } end
  local reads = 0
  local t = { head = "first" }
  function t:read(...)
    reads = reads + 1
    assert(select("#", ...) == 3)
    return nil, "discard"
  end
  for _, ready in ipairs({true, false}) do
    t.ready = ready
    local returned = pack(relay(t, false, 7, nil))
    local passed = forward(t, pack, false, 7, nil)
    for _, values in ipairs({returned, passed}) do
      assert(values.n == 5)
      assert(values[1] == "first" and values[2] == nil)
      assert(values[3] == false and values[4] == 7 and values[5] == nil)
    end
  end
  assert(reads == 4)
end

do
  local trace, target = {}, {}
  local function step(name, value)
    return function()
      trace[#trace + 1] = name
      return value, "extra"
    end
  end
  local function expect(expected)
    assert(table.concat(trace, ",") == expected)
    trace = {}
  end
  for _, first in ipairs({false, "present"}) do
    for _, second in ipairs({false, "accept"}) do
      local a, b = step("first", first), step("second", second)
      store_lazily(step("receiver", target), step("key", "x"), a, b, step("rhs", false))
      assert(target.x == first)
      expect(first and "receiver,key,first" or "receiver,key,first,second,rhs")

      local picked, extra = choose_literal(a, b, step("rhs", target))
      local expected = target
      if first or second then expected = true end
      assert(picked == expected and extra == nil)
      expect(first and "first" or second and "first,second" or "first,second,rhs")

      local head, values = build_result(target, a, b, 7, nil, 9)
      assert(head == target and values[1] == second)
      assert(values[2] == 7 and values[3] == nil and values[4] == 9)
      expect(first and "first,second,second" or "first,second")
    end
  end
end
