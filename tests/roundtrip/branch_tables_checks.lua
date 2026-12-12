local tools = make_tools()
assert(tools.inc(5) == 6 and tools.dec(2) == 1)

local api = {mode = "run", wait = 30, more = true}
local calls = {}
local function emit(delay, read)
  calls[#calls + 1] = {delay, read}
  return true
end
local apply = setup(api, emit)
apply()
assert(api.job.delay == 1 and #calls == 0)
api.mode, api.state = "pause", "ready"
apply()
assert(api.backup.delay == 3 and #calls == 3)
for i = 1, 3 do
  assert(calls[i][1] == 30 and calls[i][2]() == i)
end
api.mode, api.force, api.more, api.wait = "run", true, false, nil
apply()
assert(#calls == 5 and calls[4][1] == 5 and calls[5][2]() == 2)
