local result
local function save(x) result = x end
SelectAction(true, true, "low", save)
assert(result() == "LOW")
SelectAction(true, false, "test", save)
assert(result == "TEST")
SelectAction(false, true, "", save)
assert(result == false)
assert(SelectCallback("twice", 3)() == 8)
assert(SelectCallback("square", 3)() == 16)
assert(SelectCallback("once", 3)() == 4)
assert(SelectCallback(false, 3)() == 3)
local task = ReadTask(function()
  return { owner = "user", id = 5, kind = "build", stage = "ready" }
end)
local owner, id, kind, stage = task()
assert(owner == "user" and id == 5 and kind == "build" and stage == "ready")
local pair = { x = 4, y = 8 }
local x, y = ResetPair(pair)
assert(x == 4 and y == 8 and pair.x == nil and pair.y == nil)
local policy = Policy({ mode = "on-error" })
assert(policy(0) == 0 and policy(1) == 42)
local queue = { mode = "full" }
local route = Route({ queue = queue })
assert(route(1)() == 0 and route(3)() == 10)
queue.slow = true
assert(route(3)() == 100)
local fields = {}
local update = UpdatePair(fields, function() return 10, 20, 30 end)
update(false)
assert(fields.first == 10 and fields.second == 20 and fields.stamp == 30)
update(true)
assert(next(fields) == nil)
local role = { name = "staff", active = true }
local function yes() return true end
local check = CheckAccess({ role = role, visible = true }, role, yes)
assert(check(yes, "user") and not check(yes, "guest"))
local copy = CopyType({ size = 3 })
local out = copy({}, { kind = "file" })
assert(out.kind == "file" and out.size == 3)
