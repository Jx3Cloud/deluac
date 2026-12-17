//! A terminal goto can skip the declaration of a later captured value.
//! The earlier captures still need a fresh binding on each iteration.

use super::readable::Case;

pub(super) const CASE: Case = Case {
  program: r#"
function Filter(save, check)
  for i, v in ipairs({1, 2, 3}) do
    if check(v) then goto step end
    local n = v + 10
    save(function() return n end)
    ::step::
  end
end

function Collect(save, check)
  for i = 1, 3 do
    local v = i
    local m = v
    save(function() return m end)
    if check(1, v) or check(2, v) or check(3, v) then goto step end
    local x = v + 1
    local y = check(4, m)
    save(function() return x, y end)
    x = x + 10
    ::step::
  end
end

function Nested(save, check)
  for i, v in ipairs({1, 2, 3}) do
    local m = check(0, v)
    save(function() return m end)
    if check(1, v) then
      save(function() return m end)
      goto step
    end
    local x = v + 1
    do
      local y = check(2, m)
      save(function() return x, y end)
      x = x + 10
    end
    ::step::
  end
end
"#,
  exercise: r#"
local saved = {}
local function save(f) saved[#saved + 1] = f end
Filter(save, function(v) return v == 2 end)
assert(#saved == 2 and saved[1]() == 11 and saved[2]() == 13)
saved = {}
Collect(save, function(k, v)
  if k == 4 then return v * 10 end
  return v == 2 and k == 3
end)
for _, f in ipairs(saved) do print(f()) end
saved = {}
Nested(save, function(k, v)
  if k == 1 then return v == 2 end
  return v + k
end)
for _, f in ipairs(saved) do print(f()) end
"#,
  inspect: |source, stripped| {
    if !stripped {
      assert!(source.contains("if not check(v) then"), "{source}");
      assert!(source.contains("local n = v + 10"), "{source}");
      assert_eq!(source.matches("local x = v + 1").count(), 2, "{source}");
      assert!(source.contains("local y = check(4, m)"), "{source}");
    }
    assert!(!source.contains("Cell[1]"), "{source}");
    assert!(
      !source.contains("goto ") && !source.contains("::"),
      "{source}"
    );
  },
};
