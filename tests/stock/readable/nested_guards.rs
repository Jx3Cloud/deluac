//! Keep the second test conditional when two paths share an action.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function KeepRows(ready, failed, send)
    for i = 1, 4 do
      if ready(i) then
        if failed(i) then break end
      else
        break
      end
      send(i)
    end
  end

  function SelectLabel(ready, enabled, send)
    if ready() then
      if enabled() then send("ok") else send("skip") end
    else
      send("skip")
    end
  end

  function Restore(ready, row, send)
    if ready() then
      if row.invalid then send("skip") else send("ok") end
    else
      send("skip")
    end
  end

  function StopWith(mode, ready, failed, send)
    for i = 1, 4 do
      if mode(i) then
        send(i)
      elseif ready(i) then
        if failed(i) then break end
      else
        break
      end
    end
  end

  function ChooseRow(row, supply, reject, ...)
    if row then
      if row.ok then return supply(...) else return reject(...) end
    else
      return reject(...)
    end
  end

  function RejectRange(x, y, closed, send)
    if x < y then
      if closed then send("reject") else send("keep") end
    else
      send("reject")
    end
  end

  function ResultCount(ok, condition, reply, ...)
    if ok then
      if condition then return reply(...) else return "fallback" end
    else
      return (reply(...))
    end
  end
"#,
  exercise: r#"
  local trace = ""
  local function log(value) trace = trace .. value end
  local function flag(label, result)
    return function()
      log(label)
      return result, 9
    end
  end
  local function all(...) return ... end
  local function one(x) return x end
  for _, a in ipairs({false, 0}) do
    for _, b in ipairs({false, true}) do
      trace = ""
      SelectLabel(flag("A", a), flag("B", b), log)
      assert(trace == (not a and "Askip" or b and "ABok" or "ABskip"))
      local row = setmetatable({}, {__index = flag("B", b)})
      trace = ""
      Restore(flag("A", a), row, log)
      assert(trace == (not a and "Askip" or b and "ABskip" or "ABok"))
      trace = ""
      local n = select('#', ChooseRow(a and row, all, one, 1, nil, 3))
      assert(n == (a and b and 3 or 1))
      assert(trace == (a and "B" or ""))
      assert(select('#', ResultCount(a, b, all, 1, nil, 3)) == (a and b and 3 or 1))
    end
  end
  local function active(i) return i < 3 end
  trace = ""
  KeepRows(active, flag("B", false), log)
  assert(trace == "B1B2")
  trace = ""
  StopWith(function(i) return i == 1 end, active, flag("B", false), log)
  assert(trace == "1B")
  trace = ""
  RejectRange(0/0, 1, false, log)
  RejectRange(0, 1, false, log)
  RejectRange(0, 1, true, log)
  assert(trace == "rejectkeepreject")
  return trace
"#,
  inspect: |source, _| {
    for name in ["SelectLabel", "Restore"] {
      let body = function(source, name);
      assert_eq!(body.matches("skip").count(), 1, "{body}");
      assert_eq!(body.matches("if ").count(), 1, "{body}");
    }
    for name in ["KeepRows", "StopWith"] {
      let body = function(source, name);
      assert_eq!(body.matches("break").count(), 1, "{body}");
      assert!(body.contains(" or "), "{body}");
    }
    let choose = function(source, "ChooseRow");
    assert!(choose.contains(" and "), "{choose}");
    assert_eq!(choose.matches("return ").count(), 2, "{choose}");
    let range = function(source, "RejectRange");
    assert!(range.contains("not (") && range.contains(" or "), "{range}");
    assert_eq!(range.matches("reject").count(), 1, "{range}");
    let count = function(source, "ResultCount");
    assert!(count.contains("return ("), "{count}");
  },
};
