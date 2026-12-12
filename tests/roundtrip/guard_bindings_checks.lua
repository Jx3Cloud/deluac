local kind, text, enabled = Label({kind = "event", enabled = true})
assert(kind == "event" and text == kind and enabled)
assert(Label(nil) == nil)
local reading, opened, problem = ReadLine(function() return nil, "late" end, "r")
assert(reading and not opened and problem == "late")
assert(not ReadLine(nil, "w"))
local function echo(mode) return mode end
local stream, mode = OpenLog(echo, true, true)
assert(stream == "ab" and mode == stream)
assert(OpenLog(echo, false, false) == "w")
assert(Extract("key:value") == "KEY")
assert(Extract("root/data") == "DATA" and Extract("none") == "NONE")
local sequence = { { tag = "first" }, { tag = "first" }, { tag = "last" } }
local function read(i) return sequence[i] end
assert(Walk(read, 1) == 3 and Walk(read, 3) == 4 and Walk(read, 4) == 4)
local options = { step = 2, stop = 4 }
local first, second = Advance(options, 2)
assert(first == 4 and second == 4 and Advance(options, 3) == nil)
local out = {}
local item = { kind = "row" }
assert(PickOne({items = {item}}, out) == item and out.kind == "row")
assert(PickOne({}, out) == 0)
local data = SetRecord({ { info = {}, details = {} } }, function() return 7 end)
assert(data[1].info.id == 7 and data[1].details.name == "ok" and data[1].details.code == 2)
local seen
local function log(delay) seen = delay end
local function now() return 10 end
assert(Delay(now, nil, log, { offset = 4 }) == 6 and seen == 6)
assert(Delay(function() end, now, log, { offset = 3 }) == 7 and seen == 7)
local input = { label = "ok", list = { 3 } }
local result, args = MakeArgs(input, function() return true end, nil)
assert(result[1] == "ok" and args == input.list)
local function group() return "group" end
assert(not Compare(1, 2, function() return true end, group))
assert(Compare(1, 2, function() return false end, group))
