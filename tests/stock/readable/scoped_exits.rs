//! Prefer guard clauses when the alternative's local scope ends at the return.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function KnownCall(run, x)
    if run() or true then
      return x
    else
      return true or x
    end
  end
  function Choose(skip, get, use)
    if skip then
      return use(false)
    else
      local a, b = get()
      return use(a, b)
    end
  end
  function Captured(skip, get)
    if skip then
      return false
    else
      local item = get()
      return function() return item end
    end
  end
  function Dispatch(mode, get, act)
    if mode == 0 then
      return false
    elseif mode == 1 then
      return true
    else
      local item = get()
      act(item)
    end
  end
  function Continue(skip, get, act)
    if skip then
      act(false)
    else
      local item = get()
      act(item)
    end
    return act(true)
  end
  function EndLoop(skip, get)
    for i = 1, 3 do
      if skip then
        break
      else
        local item, status = get()
        return status and item
      end
    end
    return false
  end
  function RepeatScope(active, get, act)
    local item = false
    local i = 0
    repeat
      i = i + 1
      if active then
        return true
      else
        local item = get()
        act(item)
      end
    until item or i >= 2
    return i
  end
  local kind = type
  local defaults = { read = function() return "empty" end }
  function Reader(input)
    if input then
      if kind(input) == "string" then
        local data = { input, "eof" }
        local index = 0
        local limit = #data
        return function()
          index = index + 1
          if index <= limit then return data[index] end
        end
      end
      if not input.read then error("invalid input") end
      return function() return input:read() end
    else
      return defaults.read
    end
  end
  function SelectLabel(row)
    if not row.parent then
      return row.name
    else
      local name = row.parent.name
      local label
      if row.alias then
        label = "a" .. row.alias
      elseif row.key then
        label = "k" .. tostring(row.key)
      else
        label = "v" .. tostring(row.value)
      end
      return ("%s/%s"):format(label, name)
    end
  end
"#,
  exercise: r#"
  local seen = {}
  for key in pairs(_G) do seen[key] = true end
  local checks = 0
  local function check()
    checks = checks + 1
    return checks == 1
  end
  assert(KnownCall(check, "yes") == "yes")
  assert(KnownCall(check, false) == false)
  assert(checks == 2)
  local calls = 0
  local function get() calls = calls + 1 return calls, true end
  local trace = {}
  local function act(...)
    trace[#trace + 1] = tostring((...))
    return ...
  end
  assert(Choose(true, get, act) == false)
  local n, ok = Choose(false, get, act)
  assert(n == 1 and ok)
  assert(Captured(true, get) == false)
  local stored = Captured(false, get)
  assert(Dispatch(0, get, act) == false)
  assert(Dispatch(1, get, act) == true)
  Dispatch(2, get, act)
  assert(Continue(false, get, act))
  assert(Continue(true, get, act))
  assert(not EndLoop(true, get))
  assert(EndLoop(false, get) == 5)
  assert(RepeatScope(true, get, act) == true)
  assert(RepeatScope(false, get, act) == 2)
  assert(calls == 7 and stored() == 2)
  assert(table.concat(trace, ",") == "false,1,3,4,true,false,true,6,7")
  local read = Reader("line")
  assert(read() == "line" and read() == "eof" and read() == nil)
  assert(Reader({ read = function() return "stream" end })() == "stream")
  assert(Reader(false)() == "empty")
  assert(not pcall(Reader, {}))
  local row = { name = "root" }
  assert(SelectLabel(row) == "root")
  assert(SelectLabel({ parent = row, alias = "x" }) == "ax/root")
  assert(SelectLabel({ parent = row, key = 3 }) == "k3/root")
  assert(SelectLabel({ parent = row, value = 4 }) == "v4/root")
  for key in pairs(_G) do assert(seen[key], key) end
  return stored()
"#,
  inspect: |source, _| {
    let known = function(source, "KnownCall");
    assert!(
      known.contains("()\n  return ") && !known.contains("if "),
      "{known}"
    );
    for name in ["KnownCall", "Choose", "Captured", "Dispatch", "EndLoop"] {
      let body = function(source, name);
      assert!(
        !body
          .lines()
          .any(|line| matches!(line.trim(), "else" | "do")),
        "{body}"
      );
    }
    let reader = function(source, "Reader");
    let first = reader.find("return function").unwrap();
    let fallback = reader.rfind(".read").unwrap();
    assert!(
      first < fallback && reader.matches("return function").count() == 2,
      "{reader}"
    );
    assert!(
      reader.lines().nth(1).unwrap().trim().starts_with("if "),
      "{reader}"
    );
    let label = function(source, "SelectLabel");
    assert_eq!(label.matches("local ").count(), 2, "{label}");
    let continuation = function(source, "Continue");
    assert!(continuation.contains("else\n"), "{continuation}");
  },
};
