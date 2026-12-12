local records = {}
local failure = ReadInto(records, { 1, 2, 3 }, function(id)
  if id == 2 then return nil, "stop" end
  return id * 2
end)
assert(failure == "item 2: stop" and records[1] == 2 and records[3] == nil)
local out = {}
local err = PushResults(out, function(read) return read(), "done" end)
assert(out.current == 9 and err == "done")
local left, right = Parse("15:230")
assert(left == "2" and right == "30")
local ops = Register().ops.list
assert(ops.read() == "first" and ops.next() == "firstlast")
assert(ops.tail() == "last" and ops.get() == "first")
local client = {}
function client:connect(name, options)
  if name == "offline" then return nil, "closed" end
  return options
end
assert(Connect(client, { socket = "local", opts = "ok" }) == "ok")
local ok, message = Connect(client, { host = "offline" })
assert(ok == nil and message == "closed")
local details = WrapDetails(out, function(name) return #name, name end)
assert(details("row") == 6 and out.last == "row")
local key = ReplaceKey(out, "old", function() return 7, "new" end)
assert(key == "new" and out.new == 7 and out.old == nil)
KeepResults(out, function() return 12, 34 end, function(t)
  assert(t.first == 12 and t.second == 34)
end)
