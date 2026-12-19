//! A parameter used as a callback is distinct from the result of a call.
use super::Case;

pub(super) const CASE: Case = Case {
  program: r#"
  function Filter(rows, accept, emit)
    for i = 1, #rows do
      if accept(rows[i]) then emit(rows[i]) end
    end
  end
  function Checked(value, check, enabled)
    if enabled and not check(value) then return "rejected" end
    return "ok"
  end
  function Either(first, second)
    if first() or second() then return "ok" end
  end
  function Twice(read)
    if read() then return read() end
  end
  function WithGlobal(check)
    if check() then return predicate end
  end
  function Visit(rows, emit)
    for i = 1, #rows do emit(rows[i]) end
  end
  function Maybe(notify)
    if notify then notify("ready") end
  end
  function Choose(ok, yes, no)
    if ok then yes("yes") else no("no") end
  end
  function Install(target, send)
    target.sink = send
    send("saved")
  end
  function Exchange(notify, other)
    local function change() notify = other end
    notify("before")
    return change
  end
  function Log(notify)
    notify(callback)
  end
  function Count(get)
    return get() + 1
  end
"#,
  exercise: r#"
  callback = "global"
  predicate = "global predicate"
  local picked = {}
  local function even(i) return i % 2 == 0 end
  Filter({1, 2, 3, 4}, even, function(x) picked[#picked+1] = x end)
  assert(#picked == 2 and picked[1] == 2 and picked[2] == 4)
  assert(Checked(3, even, true) == "rejected")
  assert(Checked(3, error, false) == "ok")
  local function yes() return 0, false end
  assert(Either(yes, error) == "ok")
  assert(select('#', Twice(yes)) == 2)
  assert(WithGlobal(yes) == "global predicate")
  local log = {}
  local function collect(v) log[#log+1] = v end
  Visit({"one", "two"}, collect)
  Maybe(collect)
  Maybe(nil)
  Choose(true, collect, error)
  Choose(false, error, collect)
  local target = {}
  Install(target, collect)
  assert(target.sink == collect)
  Exchange(collect, error)()
  Log(collect)
  assert(Count(function() return 3, 0 end) == 4)
  local result = table.concat(log, " ")
  assert(result == "one two ready yes no saved before global")
  return result
"#,
  inspect: |source, stripped| {
    let check = |part: &str| assert!(source.contains(part), "missing {part}\n{source}");
    if stripped {
      check("Filter(items, predicate, callback)");
      check("predicate(items[index])");
      check("Checked(arg1, predicate, arg3)");
      check("Either(arg1, arg2)");
      check("Twice(arg1)");
      check("WithGlobal(arg1)");
      check("Visit(items, callback)");
      check("callback(items[index])");
      check("Maybe(callback)");
      check("Choose(arg1, arg2, arg3)");
      check("Install(arg1, sink)");
      check("Exchange(arg1, arg2)");
      check("Log(arg1)");
      check("arg1(callback)");
      check("Count(arg1)");
    } else {
      check("Filter(rows, accept, emit)");
      check("Checked(value, check, enabled)");
      check("Visit(rows, emit)");
      check("Maybe(notify)");
      check("Install(target, send)");
    }
  },
};
