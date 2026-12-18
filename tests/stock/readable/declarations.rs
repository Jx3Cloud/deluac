//! Distinguish a shared declaration from consecutive or dependent locals.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Theme(light, options, send)
    local settings = options.settings or {}
    if not settings.quiet then send("ready") end
    local background
    if light then background = "light" else background = "dark" end
    send(background)
    return background
  end
  function Level(enabled, report)
    local value
    if enabled then value = 0 else value = 10 end
    report(value)
    return function() return value end
  end
  function Snapshot(row, touch, consume)
    touch(row)
    local x
    x = row.id
    local function get() return x end
    consume(get())
    return get()
  end
  function Optional(flag, selected, fallback)
    local result
    if flag then result = selected else result = fallback end
    return result
  end
  function Frame(input, make)
    local out = make(input)
    local key, slot, saved = input.key, 4, input.seed
    out[key], key = nil, input.first, nil
    return out, slot, key, saved
  end
  function Preserve(row, make, probe)
    local out = make(row)
    local x, y = row.x, row.y
    local first, empty, last = probe(), nil, nil
    out[x], x = nil, row.first, nil
    return out, x, y, first, empty, last
  end
  function Step(row, make, probe)
    local out = make(row)
    local value = row.value
    local dummy = 1
    local x, y = row.x, row.y
    local left, right, extra = 2, probe()
    return x, y, left, right, extra
  end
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
  do
    local row = { key = "k", seed = "s", first = 17, x = "a", y = "b" }
    local function make() return { k = 9, a = 5 } end
    local function read() return 3, 4, 5 end
    local t, slot, key, saved = Frame(row, make)
    assert(t.k == nil and t.a == 5 and slot == 4 and key == 17 and saved == "s")
    local u, x, y, a, b, c = Preserve(row, make, read)
    assert(u.a == nil and u.k == 9 and x == 17 and y == "b" and a == 3 and b == nil and c == nil)
    local v, w, i, j, k = Step(row, make, read)
    assert(v == "a" and w == "b" and i == 2 and j == 3 and k == 4)
  end
  do
    local last
    local function send(value) last = value end
    assert(Theme(true, {}, send) == "light" and last == "light")
    assert(Theme(nil, {}, send) == "dark" and last == "dark")
    assert(Level(true, send)() == 0 and last == 0)
    assert(Level(false, send)() == 10 and last == 10)
    local row = {}
    local function touch(t) t.id = 42 end
    assert(Snapshot(row, touch, send) == 42 and last == 42)
    assert(Optional(true, false, "fallback") == false)
    assert(Optional(true, nil, "fallback") == nil)
    assert(Optional(false, nil, "fallback") == "fallback")
  end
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
  let theme = function(source, "Theme");
  let flag = if stripped { "arg1" } else { "light" };
  assert!(
    theme.contains(&format!(r#" = {flag} and "light" or "dark""#)),
    "{theme}"
  );
  let level = function(source, "Level");
  assert!(level.contains(" and 0 or 10"), "{level}");
  let snapshot = function(source, "Snapshot");
  let init = if stripped {
    "local id = arg1.id"
  } else {
    "local x = row.id"
  };
  assert!(snapshot.contains(init), "{snapshot}");
  let optional = function(source, "Optional");
  assert!(!optional.contains(" and "), "{optional}");
  let step = function(source, "Step");
  assert!(step.contains("local x, y = "), "{step}");
  if !stripped {
    let frame = function(source, "Frame");
    assert!(
      frame.contains("local key, slot, saved = input.key, 4, input.seed"),
      "{frame}"
    );
    let preserve = function(source, "Preserve");
    assert!(
      preserve.contains("local first, empty, last = (probe())"),
      "{preserve}"
    );
    assert!(
      step.contains("local left, right, extra = 2, probe()"),
      "{step}"
    );
  }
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
