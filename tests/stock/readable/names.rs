//! Disjoint local lifetimes can share a physical slot.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Counters(row, send)
    local n = row.count
    send(n)
    n = n + 1
    send(n)
    return n
  end
  function Messages(row, fallback, send)
    local m = row.message
    send(m)
    m = m or fallback
    send(m)
    return m
  end
  function Label(row, fallback, send)
    local text = row and row.label or fallback
    send(text)
    return text
  end
  function Code(row, send)
    local number = row ~= nil and row.code
    send(number)
    return number
  end
  function Different(row, send)
    local field = row.title
    send(field)
    field = row.subtitle
    send(field)
    return field
  end
  function Shadow(row, send)
    local n = row.count
    send(n)
    n = n + 1
    send(n)
    return count, n
  end
  function Branch(flag, get, use)
    if flag then
      local width, height = get(1)
      use(width, height)
      use(width, height)
    else
      local count, size = get(2)
      use(count, size)
      use(count, size)
    end
  end
  function Split(flag, use, a, b)
    if flag then
      local width, height = a, b
      use(width, height)
      use(width, height)
    else
      local height, width = b, a
      use(height, width)
      use(height, width)
    end
  end
  function Join(get, use)
    do
      local source = get(1)
      use(source)
      use(source)
    end
    local destination = get(2)
    use(destination)
    return destination
  end
  function Lines(rows, use)
    for i, text in ipairs(rows) do
      local title = text .. "."
      use(title, i)
      use(title, i)
    end
    for key, item in pairs(rows) do
      local size = #item
      use(key, item)
      use(size, size)
    end
    for first = 1, #rows do use(first, rows[first]) end
    for last = #rows, 1, -1 do use(last, rows[last]) end
  end
  function Captured(flag, get, save)
    local owner = get(1)
    if flag then
      local owner = get(2)
      save(function() return owner end)
    else
      local reader = get(3)
      save(function() return reader end)
    end
    save(function() return owner end)
  end
  function Safe(flag, get, use)
    if flag then
      local external = get(4)
      use(external)
      use(external)
    else
      local replacement = get(5)
      use(replacement)
      use(replacement)
    end
    return external
  end
"#,
  exercise: r##"
  do
    local seen
    local function send(v) seen = v end
    local row = { count = 2, message = false, code = 0, label = "label", title = "a", subtitle = "b" }
    assert(Counters(row, send) == 3 and seen == 3)
    assert(Messages(row, "empty", send) == "empty" and seen == "empty")
    assert(Label(row, "other", send) == "label" and seen == "label")
    assert(Label(nil, "other", send) == "other" and seen == "other")
    assert(Code(row, send) == 0 and seen == 0)
    assert(Code(nil, send) == false and seen == false)
    assert(Different(row, send) == "b" and seen == "b")
    local saved, n = Shadow(row, send)
    assert(saved == count and n == 3 and seen == 3)
  end
  local log = ""
  local function use(a, b)
    log = log .. tostring(a) .. tostring(b)
  end
  local function get(i) return i, i + 1 end
  Branch(true, get, use)
  Branch(false, get, use)
  assert(log == "12122323")
  log = ""
  Split(true, use, 1, 2)
  Split(false, use, 1, 2)
  assert(log == "12122121")
  log = ""
  assert(Join(get, use) == 2 and log == "1nil1nil2nil")
  log = ""
  Lines({"hi"}, use)
  assert(log == "hi.1hi.11hi221hi1hi")
  log = ""
  local saved = {}
  local function save(f) saved[#saved + 1] = f end
  Captured(true, get, save)
  Captured(false, get, save)
  assert(saved[1]() == 2 and saved[2]() == 1)
  assert(saved[3]() == 3 and saved[4]() == 1)
  external = "global"
  assert(Safe(true, get, use) == external and Safe(false, get, use) == external)
  assert(log == "4nil4nil5nil5nil")
  return log
"##,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let branch = function(source, "Branch");
  let split = function(source, "Split");
  let join = function(source, "Join");
  let lines = function(source, "Lines");
  let safe = function(source, "Safe");
  if stripped {
    for (name, declaration) in [
      ("Counters", "local count = "),
      ("Messages", "local message = "),
      ("Label", "local label = "),
      ("Code", "local code = "),
      ("Shadow", "local count_2 = "),
    ] {
      let body = function(source, name);
      assert!(body.contains(declaration), "{body}");
    }
    let different = function(source, "Different");
    assert!(
      !different.contains("local title = ") && !different.contains("local subtitle = "),
      "{different}"
    );
    assert!(
      !branch.contains("width") && !branch.contains("count"),
      "{branch}"
    );
    assert!(
      !lines.contains("title") && !lines.contains("last"),
      "{lines}"
    );
    return;
  }
  for expected in ["local width, height = get(1)", "local count, size = get(2)"] {
    assert!(branch.contains(expected), "{branch}");
  }
  assert!(split.contains("use(width, height)"), "{split}");
  assert!(split.contains("use(height, width)"), "{split}");
  assert!(join.contains("local source = get(1)"), "{join}");
  assert!(join.contains("local destination = get(2)"), "{join}");
  for expected in [
    "for i, text in ipairs(rows)",
    "local title = text",
    "for key, item in pairs(rows)",
    "local size = #item",
    "for first = 1, #rows",
    "for last = #rows, 1, -1",
  ] {
    assert!(lines.contains(expected), "{lines}");
  }
  assert!(source.contains("local owner_2 = get(2)"), "{source}");
  assert!(source.contains("local reader = get(3)"), "{source}");
  assert!(safe.contains("local external_2 = get(4)"), "{safe}");
  assert!(safe.contains("return external\n"), "{safe}");
}
