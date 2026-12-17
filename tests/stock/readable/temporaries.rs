//! Keep a dropped reference out of a lookup callback, including nested calls and keys.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Released(w,make,probe)
    do
      local old=make()
      w[1]=old
    end
    local result
    result=probe.x
    w[2]=result
    return result
  end
  function Observed(w,make,probe)
    w[1]={data=1}
    local result
    result=probe.x
    return result
  end
  function ReadBack(w,make,probe)
    w[1]=make()
    local result
    result=probe.x
    return result
  end
  function Replacement(w,make,probe)
    w[1]=make()
    local result=1
    result=probe.x
    w[2]=result
    return result
  end
  function Repeated(w,make,probe)
    do
      local old=make()
      w[1]=old
      old=nil
    end
    local result
    result=probe.x
    w[2]=result
    return result
  end
  function Either(w,make,probe,flag)
    if flag then
      w[1]=make()
    else
      w[1]={}
    end
    local result=nil
    result=probe.x
    w[2]=result
    return result
  end
  function Stable(w,make,emit)
    w[1]=make()
    local count=nil
    count=1
    emit(count)
    return count
  end
  function Callback(watch,make,probe)
    watch(make())
    local first
    first=probe[probe.x]
    return first
  end
  function Overlap(w,make,probe)
    do
      local old,tag=make(),1
      w[1]=old
    end
    local result
    result=probe.fn()
    w[2]=result
    return result
  end
  function Hidden(make, read)
    do local old = make() end
    local value = 123
    value = read()
    return value
  end
  function Dynamic()
    ReadMarker("first")
    local unused = 89
    ReadMarker("second")
  end
  function Anchored(marker)
    marker("first")
    local unused = 89
    marker("second")
  end
"#,
  exercise: r#"
  local w=setmetatable({}, {__mode="v"})
  local function make() return {} end
  local trace=""
  local probe=setmetatable({}, {__index=function(_,key)
    collectgarbage()
    local state=w[1] and "live" or "empty"
    trace=trace..state
    if key=="fn" then return function() return state end end
    return state
  end})
  for _,fn in ipairs({Released,Observed,ReadBack,Replacement,Repeated,Either}) do
    assert(fn(w,make,probe)=="empty")
  end
  assert(Either(w,make,probe,true)=="empty")
  assert(Stable(w,make,function(n) assert(n==1) end)==1)
  Callback(function(v) w[1]=v end,make,probe)
  Overlap(w,make,probe)
  assert(trace == ("empty"):rep(7) .. "liveemptyempty", trace)
  local function hidden()
    local item = {}
    w[1] = item
    return item
  end
  assert(Hidden(hidden, function() return probe.x end) == "empty")
  local calls = ""
  local function marker(value) calls = calls .. value end
  setmetatable(_G, {__index = function(_, name)
    if name == "ReadMarker" then
      collectgarbage()
      assert(w[1] == nil)
      local nonce = {}
      local function record(value)
        marker(value)
        return nonce
      end
      w[1] = record
      return record
    end
  end})
  Dynamic()
  setmetatable(_G, nil)
  Anchored(marker)
  assert(calls == "firstsecondfirstsecond")
  return trace .. calls
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let stable = function(source, "Stable");
  assert!(!stable.contains("= nil"), "{stable}");
  if !stripped {
    assert!(stable.contains("local count = 1"), "{stable}");
  }
  let dynamic = function(source, "Dynamic");
  assert!(dynamic.contains("89"), "{dynamic}");
  let anchored = function(source, "Anchored");
  assert!(!anchored.contains("89"), "{anchored}");
}
