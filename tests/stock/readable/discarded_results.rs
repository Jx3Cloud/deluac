//! A call can stand alone only if none of its results must survive.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Send(emit, ...)
    local ignored = emit(...)
  end
  function SendPair(emit, read)
    local a, b = emit(read())
  end
  function Dispatch(obj, flag)
    if flag then
      local ignored = obj:send(2)
    end
  end
  function Report(emit, ready)
    local ignored = emit(3)
    if ready then return 4 end
    return 5
  end
  function Select(emit, flag)
    if flag == 1 then
      local ignored = emit(6)
      return true
    elseif flag == 2 then
      local ignored = emit(7)
    end
  end
  function Reuse(emit)
    do local a, b = emit(8) end
    emit(9)
  end
  function When(emit, ready)
    local ignored = ready and emit(10)
  end
  function Unless(obj, ready)
    local ignored = ready or obj:send(11)
  end
  function Continue(emit, x, y)
    local ignored = emit(12)
    y = x
    return y
  end
  function Partial(read)
    local first, second = read()
    return second
  end
  function Save(read)
    local item = read()
    return function() return item end
  end
  function Choose(read, flag)
    local item = read()
    if flag then return item end
    return false
  end
  function Observe(make, inspect, flag)
    local keep = make()
    if flag then inspect() end
  end
  function Guarded(make, inspect, flag)
    local keep = flag and make()
    inspect()
  end
  function Lookup(make, obj)
    local keep = make()
    return obj.live
  end
  function RepeatCall(make, inspect)
    for i = 1, 2 do
      local keep = make()
      inspect()
    end
  end
  "#,
  exercise: r#"
  local log = {}
  local function emit(n, ...)
    log[#log + 1] = n
    if n == 1 then
      assert(select('#', ...) == 2)
      local a, b = ...
      assert(a == nil and b == 9)
    end
    return 11, nil, 33
  end
  local function read() return 1, nil, 9 end
  assert(select('#', Send(emit, 1, nil, 9)) == 0)
  assert(select('#', SendPair(emit, read)) == 0)
  local obj = { send = function(self, n) return emit(n) end }
  Dispatch(obj, false)
  Dispatch(obj, true)
  assert(Report(emit, true) == 4 and Report(emit, false) == 5)
  assert(Select(emit, 1) == true)
  assert(select('#', Select(emit, 2)) == 0)
  Reuse(emit)
  When(emit, false)
  When(emit, 0)
  Unless(obj, "")
  Unless(obj, nil)
  assert(Continue(emit, 13, 14) == 13)
  assert(table.concat(log, ",") == "1,1,2,3,3,6,7,8,9,10,11,12")
  assert(not pcall(Send, error, "failed"))
  assert(Partial(function() return 1, 2 end) == 2)
  assert(Save(read)() == 1)
  assert(Choose(read, true) == 1 and Choose(read, false) == false)

  local weak = setmetatable({}, { __mode = "v" })
  local function make()
    local item = {}
    weak[1] = item
    return item
  end
  local function inspect()
    collectgarbage()
    assert(weak[1] ~= nil)
    return true
  end
  Observe(make, inspect, true)
  Guarded(make, inspect, true)
  assert(Lookup(make, setmetatable({}, { __index = inspect })))
  RepeatCall(make, inspect)
  return "ok"
  "#,
  inspect: |source, _| {
    for name in [
      "Send", "SendPair", "Dispatch", "Report", "Select", "Reuse", "When", "Unless", "Continue",
    ] {
      let body = function(source, name);
      assert!(!body.contains("local "), "{body}");
    }
    for name in ["Observe", "Guarded", "Lookup", "RepeatCall"] {
      let body = function(source, name);
      assert!(body.contains("local "), "{body}");
    }
  },
};
