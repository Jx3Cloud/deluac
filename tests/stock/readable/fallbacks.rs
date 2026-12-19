//! Combine paths to a single fallback without evaluating a skipped test.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Reserved(spill, src, enabled, report)
    spill()
    local value = src.x
    if enabled then src.z = value
    elseif enabled then report(value)
    else src.z = value end
    return src.last
  end
  function Alert(blocked, check, log)
    if blocked() then log("fallback")
    elseif check() then log("accepted")
    else log("fallback") end
  end
  function Pick(row, limit, accept, reject, ...)
    if row < limit then return reject(...)
    elseif row.enabled then return accept(...)
    else return reject(...) end
  end
  function Route(mode, active, out)
    if mode == "quiet" then out.state = "silent"
    elseif mode == "busy" then out.state = "waiting"
    elseif active then out.state = "ready"
    else out.state = "waiting" end
  end
  function Similar(a, b, f)
    if a then return f("first")
    elseif b then return f("second")
    else return (f("first")) end
  end
  function Audit(a, b, log)
    if a then log("fallback") log("closed")
    elseif b then log("accepted")
    else log("fallback") log("closed") end
  end
  function StopAt(a, b, log)
    for i = 1, 3 do
      if a(i) then break
      elseif b(i) then log(i)
      else break end
    end
  end
"#,
  exercise: r#"
  local trace = ""
  local function log(x) trace = trace .. x end
  local function test(k, v)
    return function() log(k) return v, true end
  end
  local function many(...) return ..., nil, 9 end
  local function one(x) return x end
  for _, a in ipairs({false, true}) do
    for _, b in ipairs({false, 0}) do
      trace = ""
      Alert(test("A", a), test("B", b), log)
      assert(trace == (a and "Afallback" or b and "ABaccepted" or "ABfallback"))
      trace = ""
      Audit(a, b, log)
      assert(trace == (not a and b and "accepted" or "fallbackclosed"))
      local mt = {__lt=test("<", a), __index=test("?", b)}
      local row = setmetatable({}, mt)
      trace = ""
      local n = select('#', Pick(row, row, one, many, false, 1))
      assert(n == (not a and b and 1 or 3))
      assert(trace == (a and "<" or "<?"))
      local out = {}
      Route(a and "busy" or "other", b, out)
      assert(out.state == (not a and b and "ready" or "waiting"))
      assert(select('#', Similar(a, b, many)) == ((a or b) and 3 or 1))
    end
  end
  trace = ""
  StopAt(function(i) return i == 3 end, test("B", true), log)
  assert(trace == "B1B2")
  collectgarbage("stop")
  local held = setmetatable({}, { __mode = "v" })
  local function token(i)
    local t = {}
    held[i] = t
    return t
  end
  local function spill()
    local first, second, third = token(1), token(2), token(3)
  end
  local seen = ""
  local function observe(_, key)
    collectgarbage()
    seen = seen .. key .. tostring(held[1] ~= nil) .. tostring(held[2] ~= nil)
    return key
  end
  local src = setmetatable({}, { __index = observe, __newindex = observe })
  assert(Reserved(spill, src, false, error) == "last")
  collectgarbage("restart")
  return trace .. seen
"#,
  inspect: |source, _| {
    // The skipped call keeps a temporary from spill alive through src.x.
    let reserved = function(source, "Reserved");
    assert!(reserved.contains("if "), "{reserved}");
    for name in ["Alert", "Audit"] {
      let body = function(source, name);
      assert_eq!(body.matches("fallback").count(), 1, "{body}");
      assert!(body.contains(" and ") && !body.contains("elseif"), "{body}");
    }
    let pick = function(source, "Pick");
    assert!(pick.contains("not (") && pick.contains(" and "), "{pick}");
    let route = function(source, "Route");
    assert_eq!(route.matches("waiting").count(), 1, "{route}");
    assert!(route.contains("~= \"busy\" and "), "{route}");
    let similar = function(source, "Similar");
    assert_eq!(similar.matches("first").count(), 2, "{similar}");
    let stop = function(source, "StopAt");
    assert_eq!(stop.matches("break").count(), 1, "{stop}");
  },
};
