//! Keep a private nil declaration inside the branch or iteration that owns its slot.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Inside(ok, take, save)
    if ok then
      do
        local item = take()
        save(item)
      end
      local result
      save(result)
      return result
    end
  end
  function Separate(ok, take, send)
    if ok then
      take()
      local note
      send(note)
      return note
    else
      take()
      local tag
      send(tag)
      return tag
    end
  end
  function Each(items, send)
    for i = 1, #items do
      if items[i] then
        send(i)
        local result
        send(result)
        send(result)
      end
    end
  end
  function Again(rows, save)
    local i = 0
    while i < #rows do
      i = i + 1
      if rows[i] then
        local val
        if i == 2 then val = 7 end
        save(i, val)
      end
    end
  end
  function Guarded(initial, flag, save)
    local result = initial
    if flag then
      result = nil
      save(result)
    end
    return result
  end
  function Shared(save, flag)
    local result
    local function read() return result end
    if flag then
      result = 1
      save(read())
      result = nil
      save(read())
    end
    return read
  end
"#,
  exercise: r#"
  local log = ""
  local function take()
    log = log .. "/"
    return 4
  end
  local function save(a,b)
    log = log .. tostring(a) .. ":" .. tostring(b) .. ","
  end
  for _, active in ipairs({true, false}) do
    assert(Inside(active,take,save)==nil)
    assert(Separate(active,take,save)==nil)
    assert(Guarded(3,active,save)==(not active and 3 or nil))
    assert(Shared(save,active)()==nil)
  end
  Each({0, false, true},save)
  Again({true, true, true},save)
  return log
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in ["Inside", "Separate", "Each", "Again"] {
    let body = function(source, name);
    assert!(
      !body
        .lines()
        .nth(1)
        .is_some_and(|line| line.trim().starts_with("local ") && !line.contains('=')),
      "{body}"
    );
  }
  let body = function(source, "Inside");
  if !stripped {
    assert!(body.contains("local result"), "{body}");
  }
}
