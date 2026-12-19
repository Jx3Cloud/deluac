//! A closure must capture the right iteration, including locals initialized in stages.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function AccessPair(row)
    local read, write
    local saved = row.ready and row.base
    read = function() return saved end
    write = function(v) saved = v end
    return read, write
  end

  function AccessValue(row)
    local read, unused
    local value = row.base + row.delta
    read = function() return value end
    return read
  end

  function ReadGap(row)
    local read, pending
    local value = row.ready and pending
    read = function() return value end
    pending = row.base
    return read, pending
  end

  function CallBeforeCapture(row, other)
    local read
    local saved = row.ready and other()
    read = function() return saved end
    return row.last, read
  end

  function AtEntry(sample, active)
    local first = sample()
    local count
    count = 1
    local flag
    flag = active
    local last
    last = sample()
    return function() return first, count, flag, last end
  end

  function CapturePair(run, save)
    for i = 1, 3 do
      local key
      key = i
      local item
      item = run(i)
      save(function() return key, item end)
    end
  end

  function CaptureChoice(first, other, save)
    for i = 1, 3 do
      local x
      x = i == 1 and first or other
      local y
      y = not first
      save(function() return y, x end)
    end
  end

  function CaptureAfterRead(show, run, save)
    local i = 0
    repeat
      i = i + 1
      local x
      show(x)
      x = i
      local y = run(i)
      save(function() return x end)
      show(y)
    until i == 3
  end

  function Grouped(active, save, ...)
    for i = 1, 3 do
      local selected, tag, first
      selected = i == 2
      tag = not active
      first = ...
      save(function() return selected, tag, first end)
    end
  end

  function Dependent(save, show)
    local i = 0
    repeat
      i = i + 1
      local x, y
      x = i
      y = x
      save(function() return x end)
      show(y)
    until y == 3
  end

  function GroupLiteral(run, sink)
    run()
    local first, last
    local function get() return last end
    first = false
    sink(first, get())
    last = 42
    sink(first, get())
  end

  function CaptureBeforeWrite(run, sink)
    run()
    local first, last
    local function get() return first end
    sink(get(), last)
    first = 1
    sink(get(), last)
  end

  function ObserveWrite(run, sink)
    run()
    local first, last
    local function get() return last end
    first = run(get)
    sink(first, get())
  end

  function ClearPair(save, read)
    for i = 1, 3 do
      local x, y
      x = y
      y = x
      save(function() return x end)
      read(y)
    end
  end
"#,
  exercise: r#"
  do
    local row = {ready = true, base = 3, delta = 4, last = 7}
    local read, write = AccessPair(row)
    assert(read() == 3)
    write(false)
    assert(read() == false)
    assert(AccessValue(row)() == 7)
    local get, pending = ReadGap(row)
    assert(get() == nil and pending == 3)
    local last, saved = CallBeforeCapture(row, function() return 9 end)
    assert(last == 7 and saved() == 9)
    row.ready = false
    assert(AccessPair(row)() == false)
  end
  local calls = 0
  local function sample(i)
    calls = calls + 1
    return i or calls, false
  end
  local first, count, flag, last = AtEntry(sample, false)()
  assert(first == 1 and count == 1 and flag == false and last == 2)
  local held = {}
  local function hold(f) held[#held + 1] = f end
  CapturePair(sample, hold)
  for i = 1, 3 do
    local key, item = held[i]()
    assert(key == i and item == i)
  end
  assert(calls == 5)
  for _, enabled in ipairs({true, false}) do
    held = {}
    CaptureChoice(enabled, 17, hold)
    for i = 1, 3 do
      local inverted, value = held[i]()
      assert(inverted == (not enabled))
      assert(value == (i == 1 and enabled or 17))
    end
  end
  held = {}
  local seen = 0
  CaptureAfterRead(function(value)
    seen = seen + 1
    if seen % 2 == 1 then
      assert(value == nil)
    else
      assert(value == seen / 2)
    end
  end, sample, hold)
  assert(seen == 6 and calls == 8)
  for i = 1, 3 do assert(held[i]() == i) end

  held = {}
  Grouped(false, hold, false, "unused")
  for i = 1, 3 do
    local selected, tag, first = held[i]()
    assert(selected == (i == 2) and tag and first == false)
  end
  held = {}
  local step = 0
  Dependent(hold, function(y)
    step = step + 1
    assert(y == step)
  end)
  assert(step == 3)
  for i = 1, 3 do assert(held[i]() == i) end

  held = {}
  local function run(read)
    if read then
      assert(read() == nil)
      return "ready"
    end
  end
  local seen_literal = 0
  GroupLiteral(run, function(first, last)
    seen_literal = seen_literal + 1
    assert(first == false)
    if seen_literal == 1 then assert(last == nil) else assert(last == 42) end
  end)
  assert(seen_literal == 2)
  local before_write = 0
  CaptureBeforeWrite(run, function(first, last)
    before_write = before_write + 1
    if before_write == 1 then assert(first == nil) else assert(first == 1) end
    assert(last == nil)
  end)
  assert(before_write == 2)
  ObserveWrite(run, function(first, last)
    assert(first == "ready" and last == nil)
  end)
  local reads = 0
  ClearPair(hold, function(y)
    reads = reads + 1
    assert(y == nil)
  end)
  assert(reads == 3)
  for i = 1, 3 do assert(held[i]() == nil) end
  return table.concat({calls, seen, step, reads}, ",")
"#,
  inspect: |source, stripped| {
    let pair = function(source, "AccessPair");
    assert_eq!(pair.matches("local function ").count(), 2, "{pair}");
    let value = function(source, "AccessValue");
    assert!(value.contains("return function()"), "{value}");
    if !stripped {
      let gap = function(source, "ReadGap");
      assert!(gap.contains("local read, pending"), "{gap}");
      let call = function(source, "CallBeforeCapture");
      assert!(call.contains("local read\n"), "{call}");
    }
    let literal = function(source, "GroupLiteral");
    assert!(
      literal.lines().any(|line| {
        let line = line.trim();
        line.starts_with("local ") && line.contains(", ") && line.ends_with(" = false")
      }),
      "{literal}"
    );
    for name in [
      "GroupLiteral",
      "CaptureBeforeWrite",
      "ObserveWrite",
      "AtEntry",
      "CapturePair",
      "CaptureChoice",
      "CaptureAfterRead",
      "Grouped",
      "Dependent",
      "ClearPair",
    ] {
      let body = function(source, name);
      assert!(!body.contains("[1]") && !body.contains("Cell"), "{body}");
    }
    if !stripped {
      let entry = function(source, "AtEntry");
      assert!(
        entry.contains("local count = 1") && entry.contains("local flag = active"),
        "{entry}"
      );
      let cleared = function(source, "ClearPair");
      assert!(
        cleared.contains("local x, y") && !cleared.contains("x = ") && !cleared.contains("y = "),
        "{cleared}"
      );
      let pair = function(source, "CapturePair");
      assert!(pair.contains("local key = i"), "{pair}");
      let dependent = function(source, "Dependent");
      assert!(
        dependent.contains("local x = i")
          && dependent.contains("local y = x")
          && dependent.contains("until y == 3"),
        "{dependent}"
      );
      let grouped = function(source, "Grouped");
      assert!(
        grouped.contains("local selected, tag, first = i == 2, not active, ..."),
        "{grouped}"
      );
      let choice = function(source, "CaptureChoice");
      assert!(
        choice.contains("local x = i == 1 and first or other")
          && choice.contains("local y = not first"),
        "{choice}"
      );
    }
  },
};
