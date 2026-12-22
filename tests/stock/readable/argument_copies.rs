//! A duplicate local can keep its argument alive after the parameter changes.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Visit(row, extra)
    local unused = extra
    row.count = row.count + 1
    row:visit()
  end
  function Forward(visit, a, b, c)
    local first = a
    local second = b
    local third = c
    visit(second)
  end
  function TestCopy(value, flag)
    local saved = value
    if flag then return saved end
    return false
  end
  function SaveCopy(item)
    local saved = item
    return function() return saved end
  end
  function Replace(item, inspect)
    local saved = item
    item = nil
    inspect()
  end
  function Captured(item, inspect)
    local saved = item
    local function reset() item = nil end
    reset()
    inspect()
  end
  "#,
  exercise: r#"
  local row = { count = 0, visit = function(self) self.seen = self.count end }
  Visit(row, nil)
  assert(row.seen == 1)
  local seen
  Forward(function(value) seen = value end, 10, 20, 30)
  assert(seen == 20)
  assert(TestCopy(4, true) == 4 and TestCopy(4, false) == false)
  assert(SaveCopy(row)() == row)
  local weak = setmetatable({}, { __mode = "v" })
  local function make()
    local item = {}
    weak[1] = item
    return item
  end
  local function inspect()
    collectgarbage()
    assert(weak[1] ~= nil)
  end
  Replace(make(), inspect)
  Captured(make(), inspect)
  return "ok"
  "#,
  inspect: |source, stripped| {
    let visit = function(source, "Visit");
    assert!(!visit.contains("local "), "{visit}");
    let forward = function(source, "Forward");
    assert_eq!(forward.matches("local ").count(), 1, "{forward}");
    if stripped {
      assert!(visit.contains("_arg2"), "{visit}");
      assert!(
        forward.contains("_arg2") && forward.contains("_arg4"),
        "{forward}"
      );
    }
  },
};
