//! Factor a shared action only when the selected scalar stays in evaluation order.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Output(flag, emit)
    if flag then emit("yes") else emit("no") end
  end
  function LocalTest(check, emit)
    if check() then emit("yes") else emit("no") end
  end
  function Style(active, box)
    if active then box:set("style", "on") else box:set("style", "off") end
  end
  function Report(ok, info)
    if ok then return info, "present" else return info, "absent" end
  end
  function Returns(flag, build, x)
    if flag then return build(x, "a") end
    return build(x, "b")
  end
  function SetReady(active, out)
    if active then out.status = "on" else out.status = "off" end
  end
  function Key(flag, row, key)
    if flag then row[key()] = "yes" else row[key()] = "no" end
  end
  function Different(x, f, a, b)
    if x then f(a) else f(b) end
  end
  function Weights(active, f)
    if active then f(0, false) else f(1, false) end
  end
  function EffectNode(x, f)
    if x.status then f(1) else f(2) end
  end
  function Captured(x, t, save)
    save(function() x=false end)
    if x then t:notify("yes") else t:notify("no") end
  end
  function Three(flag, f)
    if flag then f("yes","a") else f("no","b") end
  end
  function ReturnMany(ok, info, ...)
    if ok then return "yes", info, ... end
    return "no", info, ...
  end
  function Reverse(ok, f, fallback)
    if ok then f(fallback) else f("none") end
  end
  function Status(ok, name, f)
    if ok then f(name, true) else f(name, false) end
  end
  function Record(flag, output, key)
    if flag then output[key] = 1 else output[key] = 0 end
  end
  function Lookup(check, t)
    if check() then t:run(1) else t:run(2) end
  end
  function CaptureCall(a, f, update)
    local function change(g) f = g end
    if update(change,a) then f(1) else f(2) end
  end
  function Prefix(check, read, emit)
    if check() then emit(read(), 1) else emit(read(), 2) end
  end
  function Saved(x, change)
    local function flip() x = false end
    if x then return change(flip), 1 end
    return change(flip), 2
  end
  function Mixed(open, f)
    if open then return f(1) end
    return (f(2))
  end
  function Suffix(test, emit, ...)
    if test then emit("a", ...) else emit("b", ...) end
  end
  function Store(check, out, key)
    if check() then out[key()] = 1 else out[key()] = 2 end
  end
  function Message(err)
    if not err then return nil, "missing" end
    return nil, err
  end
  function NilCase(test, emit, other)
    if test then emit(nil) else emit(other) end
  end
"#,
  exercise: r#"
  local events = {}
  local function emit(x) events[#events+1] = tostring(x) end
  local function check() emit("test") return false end
  local function key() emit("key") return "index" end
  local function pair(a,b) emit(a) emit(b) end
  local function many(x,y) return x,y,nil,3 end
  local function none() end
  local function count(...) return select('#', ...) end
  Output(true,emit)
  LocalTest(check,emit)
  Style(false, {set=function(_,k,v) pair(k,v) end})
  local a,b = Report(false,42)
  assert(a == 42 and b == "absent")
  local x,y,z,w = Returns(true,many,false)
  assert(x == false and y == "a" and z == nil and w == 3)
  assert(count(Returns(false,none,0)) == 0)
  local t = {}
  SetReady(true,t)
  Key(false,t,key)
  assert(t.status == "on" and t.index == "no")
  Different(true,emit,false,7)
  Weights(0,pair)
  EffectNode({status=1},emit)
  local change
  local receiver = setmetatable({}, {__index=function()
    emit("lookup")
    if change then change() end
    return function(_,value) emit(value) end
  end})
  Captured(true,receiver,function(f) change=f end)
  Three(false,pair)
  assert(count(ReturnMany(true,4,1,nil,3)) == 5)
  local text,info,last = ReturnMany(false,false,1)
  assert(text == "no" and info == false and last == 1)
  Reverse(true,emit,nil)
  Status(nil,"status",pair)
  Record(true,t,"v")
  assert(t.v == 1)
  Lookup(check,receiver)
  CaptureCall(true,error,function(update,active) update(emit) return active end)
  Prefix(check,key,pair)
  local ok,n = Saved(true,function(flip) flip() return true end)
  assert(ok and n == 1)
  assert(count(Mixed(true,many)) == 4 and count(Mixed(false,many)) == 1)
  Suffix(false,function(...) emit(count(...)) end,nil,0)
  Store(check,t,key)
  assert(t.index == 2)
  local _,missing = Message(false)
  local _,present = Message("reported")
  assert(missing == "missing" and present == "reported")
  NilCase(true,emit,3)
  return table.concat(events, ",")
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in [
    "Output",
    "LocalTest",
    "Style",
    "Report",
    "Returns",
    "SetReady",
    "Key",
    "Weights",
    "EffectNode",
    "ReturnMany",
    "Status",
    "Record",
    "Suffix",
  ] {
    let part = body(name);
    assert!(!part.contains("if "), "{part}");
  }
  for name in [
    "Different",
    "Captured",
    "Three",
    "Reverse",
    "Lookup",
    "CaptureCall",
    "Prefix",
    "Saved",
    "Mixed",
    "Store",
    "NilCase",
  ] {
    let part = body(name);
    assert!(part.contains("if "), "{part}");
  }
  if !stripped {
    for line in [
      r#"emit(flag and "yes" or "no")"#,
      r#"box:set("style", active and "on" or "off")"#,
      r#"return build(x, flag and "a" or "b")"#,
      r#"return ok and "yes" or "no", info, ..."#,
      "output[key] = flag and 1 or 0",
      r#"return nil, err or "missing""#,
    ] {
      assert!(source.contains(line), "missing {line}\n{source}");
    }
  }
}
