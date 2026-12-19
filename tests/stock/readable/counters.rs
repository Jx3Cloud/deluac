//! Names from a whole sequence of updates in one lexical scope.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Summarize(rows)
    local seen, total, flagged = 0, 0, false
    for _, row in ipairs(rows) do
      if row.visible then
        seen = seen + 1
        total = total + row.amount
      else
        flagged = true
      end
    end
    return seen, total, flagged
  end

  function Walk(xs, show)
    local i = 1
    while xs[i] do
      show(xs[i])
      i = 1 + i
    end
    return i
  end

  function Collect(xs)
    local n = 0
    local out = {}
    for _, x in ipairs(xs) do
      if x then
        n = n + 1
        out[n] = x
      end
    end
    return out, n
  end

  function Change(xs, reset)
    local c = 0
    for _, x in ipairs(xs) do
      c = c + 1
      if x then c = reset(x) end
    end
    return c
  end

  function External(xs)
    local c = 0
    local function clear() c = 0 end
    for _, x in ipairs(xs) do
      c = c + 1
      if not x then clear() end
    end
    return c
  end

  function Collide(rows)
    local c = 0
    for _, row in ipairs(rows) do
      if row then c = c + 1 end
    end
    local count = rows.count
    return c, count
  end

  function Timing(xs)
    local c = 0
    for _, x in ipairs(xs) do
      if x then c = c + 1 else c = c + 4 end
    end
    return c
  end

  function Flip(items)
    local on = false
    for _, item in ipairs(items) do
      if item then on = not on end
    end
    return on
  end

  function Stride(items, step, emit)
    local k = 0
    while k < #items do
      k = k + step
      emit(items[k])
    end
  end

  function Reassign(src, reset)
    local k, out = 0, {}
    while k < 3 do
      k = k + 1
      out[k] = src[k]
    end
    if src.swap then k = reset() end
    return out, k
  end
"#,
  exercise: r#"
  local a = {visible = true, amount = 2}
  local count, total, flag = Summarize({a, {}, a})
  assert(count == 2 and total == 4 and flag)
  local t = {}
  assert(Walk({2, 3}, function(v) t[#t + 1] = v end) == 3)
  assert(t[1] == 2 and t[2] == 3)
  local out, n = Collect({3, false, 9})
  assert(n == 2 and out[1] == 3 and out[2] == 9)
  assert(Change({true, false}, function() return 8 end) == 9)
  assert(External({true, false, true}) == 1)
  local first, last = Collide({true, count = 8})
  assert(first == 1 and last == 8)
  assert(Timing({true, false}) == 5)
  assert(Flip({true, true, true}))
  local sum = 0
  Stride({1, 2, 3, 4}, 2, function(item) sum = sum + item end)
  assert(sum == 6)
  local copy, k = Reassign({1, 3, 5, swap = true}, function() return "done" end)
  assert(copy[3] == 5 and k == "done")
  return count, total, flag, n
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  if !stripped {
    let summary = body("Summarize");
    assert!(
      summary.contains("seen + 1") && summary.contains("flagged = true"),
      "{summary}"
    );
    return;
  }
  for (name, part) in [
    ("Summarize", "return count, total, flag"),
    ("Walk", "items[index]"),
    ("Collect", "results[index] = item"),
    ("Timing", "total = total + 4"),
    ("Collide", "local count = items.count"),
    ("Flip", "flag = not flag"),
  ] {
    let text = body(name);
    assert!(text.contains(part), "{text}");
  }
  assert!(!body("Stride").contains("local total"), "{source}");
  for name in ["External", "Change", "Reassign"] {
    let text = body(name);
    for part in ["local count", "local index", "local results", "items["] {
      assert!(!text.contains(part), "{text}");
    }
  }
}
