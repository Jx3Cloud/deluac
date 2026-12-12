local computed, original = Read()
assert(computed == 10 and original == 7)
local order = {}
local log = setmetatable({}, {
  __newindex = function(_, key, value)
    order[#order + 1] = key .. "=" .. tostring(value)
  end
})
Describe(log, { "a" })
Reset(log)
assert(table.concat(order, ",") == "size=1,index=1,last=a,half=0,live=nil,z=nil,y=nil,x=nil,done=nil")
local records = Init({ "key", "another" })
assert(records.a.count.another == 2 and records.b ~= records.c)
local a, b = ResetPair(function(left, right, callback)
  left.tag, right.tag = 1, 2
  callback()
end)
assert(a.tag == 1 and b.tag == 2)
