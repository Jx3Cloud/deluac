local history = {}
local function log(event)
  history[#history + 1] = event
end
local data = {
  previous = "old", index = "first", chosen = false, tail = 30,
  enabled = true, extra = 20, first = false, second = 50, next = "changed"
}
local src
src = setmetatable({}, {
  __index = function(_, key)
    log(key)
    if key == "check" then
      return function(self, value)
        log("check(" .. value .. ")")
        return self == src, "unused"
      end
    end
    return data[key]
  end
})
local dst = setmetatable({}, {
  __newindex = function(_, key, value)
    log(key .. "=" .. tostring(value))
  end
})
local function expect(events)
  local actual = table.concat(history, ",")
  assert(actual == events, actual)
  history = {}
end

distribute(dst, src, "chosen", 10, log)
expect("previous,old,index,chosen,check,check(chosen),tail,third=30,second=chosen,first=10")
select_pair(dst, "left", src, false)
expect("enabled,extra,other=20,left=false")
data.enabled = false
select_pair(dst, "left", src, nil)
expect("enabled,extra,other=20,left=nil")
assert(update_pair(dst, src, 0, 42) == 42)
expect("first,second,last,second=50,first=42")
data.last = 80
assert(update_pair(dst, src, 0, 42) == 80)
expect("first,second,last,second=50,first=42")
pad_pair(dst, src, function() data.first = true end)
expect("first,second,third=nil,second=50,first=false,first,second,third=nil,second=50,first=true")
assert(move_key(dst, src, "original", 17) == "changed")
expect("current,next,tail,last=30,original=17")
for _, enabled in ipairs({false, true}) do
  data.enabled = enabled
  data.current = "chosen"
  assert(keep_value(dst, src, "fallback") == "fallback")
  expect("current,enabled,out=chosen")
  assert(stage_before_identity(dst, src, "left", 41) == 41)
  expect("current,enabled,other=left,left=chosen")
  assert(stage_before_capture(dst, src, 42, "left")() == 42)
  expect("current,enabled,other=nil,left=chosen")
  assert(stage_saved_key(dst, src, "left") == "changed")
  expect("next,current,enabled,other=" .. (enabled and "true" or "changed") .. ",left=chosen")
  assert(stage_saved_receiver(dst, src) == dst)
  expect("current,out=chosen")
  assert(write_local(dst, src, "fallback") == "chosen")
  expect("current,enabled,out=chosen")
  local get = write_captured(dst, src, "fallback")
  data.current = false
  assert(get() == "chosen")
  expect("current,second=ready,first=nil,out=chosen")
end
