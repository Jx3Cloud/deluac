//! Distinguish a shared declaration from consecutive or dependent locals.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Pair(t, read, ...)
    local x, y = t.x, t.y
    local first, empty, last = read(), nil, nil
    local start, middle, finish = 1, read()
    local left, right, extra = 2, ...
    return x, y, first, empty, last, start, middle, finish, left, right, extra
  end
  function Fields(t, column)
    if column then
      local a, b = t.left, t.right
      return a, b
    end
    local x, y = t.x, t.y
    return x, y
  end
  function Apart(t, read)
    local first = t.x
    local second = t.y
    local status = read()
    local reason
    if status then reason = "done" end
    return first, second, status, reason
  end
  function Shadow(t)
    local a = t.x
    local b = a.y
    return a, b
  end
  function Reuse(t)
    local a = t.x
    local b = a.y
    return a, b, b
  end
  function Remember(t)
    local x, y = t.x, t.y
    return function() return x, y end
  end
"#,
  exercise: r#"
  local log = ""
  local point = setmetatable({}, {
    __index = function(_, k)
      log = log .. k
      return k
    end
  })
  local function read() return 3, 4, 5 end
  local x, y, a, b, c, d, e, f, i, j, k = Pair(point, read, 6, 7, 8)
  assert(log == "xy" and x == "x" and y == "y")
  assert(a == 3 and b == nil and c == nil)
  assert(d == 1 and e == 3 and f == 4)
  assert(i == 2 and j == 6 and k == 7)
  local l, r = Fields(point, true)
  assert(l == "left" and r == "right")
  local u, v, ok, why = Apart(point, read)
  assert(u == "x" and v == "y" and ok == 3 and why == "done")
  local inner = {y = 9}
  local outer, item = Shadow({x = inner})
  assert(outer == inner and item == 9)
  local reads = 0
  local object = setmetatable({}, { __index = function()
    reads = reads + 1
    return reads
  end })
  local a, b, c = Reuse({x = object})
  assert(a == object and b == 1 and c == 1 and reads == 1)
  local saved = Remember(point)
  point.x = false
  local old, new = saved()
  assert(old == "x" and new == "y")
  return log
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let pair = function(source, "Pair");
  let fields = function(source, "Fields");
  let apart = function(source, "Apart");
  let shadow = function(source, "Shadow");
  let name = if stripped { "x" } else { "a" };
  assert_eq!(shadow.matches("local ").count(), 1, "{shadow}");
  assert!(
    shadow.contains(&format!("return {name}, {name}.y")),
    "{shadow}"
  );
  let reused = function(source, "Reuse");
  assert_eq!(reused.matches("local ").count(), 2, "{reused}");
  assert_eq!(reused.matches(".y").count(), 1, "{reused}");
  assert_eq!(fields.matches("local ").count(), 2, "{fields}");
  if stripped {
    assert!(fields.contains("local left, right = "), "{fields}");
    assert!(fields.contains("local x, y = "), "{fields}");
    assert!(pair.contains("local x, y = arg1.x, arg1.y"), "{pair}");
    assert!(apart.contains("local x, y = arg1.x, arg1.y"), "{apart}");
    assert_eq!(apart.matches("local ").count(), 3, "{apart}");
    return;
  }
  for line in [
    "local x, y = t.x, t.y",
    "local first, empty, last = (read())",
    "local start, middle, finish = 1, read()",
    "local left, right, extra = 2, ...",
  ] {
    assert!(pair.contains(line), "{pair}");
  }
  assert!(fields.contains("local a, b = t.left, t.right"), "{fields}");
  assert!(fields.contains("local x, y = t.x, t.y"), "{fields}");
  assert_eq!(apart.matches("local ").count(), 4, "{apart}");
  assert!(function(source, "Remember").contains("local x, y = t.x, t.y"));
}
