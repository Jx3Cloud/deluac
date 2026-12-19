//! Generic-for names need evidence about the iterator and its result count.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  local enumerate = ipairs
  local step = next
  function Aliases(t, visit)
    local pairsOf = pairs
    for i, v in enumerate(t) do visit(i, v) end
    for k, v in pairsOf(t) do visit(k, v) end
    for k, v in step, t do visit(k, v) end
  end
  local changing = ipairs
  function Swap()
    changing = pairs
  end
  function ChangedByClosure(t, visit)
    for i, v in changing(t) do visit(i, v) end
  end
  function Patterns(text, visit)
    local scan = string.gmatch
    for part in scan(text, "%w+") do visit(part) end
    for a, b in scan(text, "(%w+)=(%w+)") do visit(a, b) end
    local s = tostring(text)
    for part in s:gmatch("%w+") do visit(part) end
  end
  function Positions(s, visit)
    local chars = utf8.codes
    for pos, c in chars(s) do visit(pos, c) end
  end
  function Changed(t, choose, visit)
    local each = ipairs
    if choose then each = pairs end
    for i, v in each(t) do visit(i, v) end
  end
  function Other(object, visit)
    for v in object:gmatch() do visit(v) end
  end
"#,
  exercise: r#"
  local sum = 0
  local function add(i, v) sum = sum + i + v end
  Aliases({2, 5}, add)
  assert(sum == 30)
  Changed({2, 5}, true, add)
  Changed({2, 5}, false, add)
  ChangedByClosure({2, 5}, add)
  Swap()
  ChangedByClosure({[2] = 3}, add)
  assert(sum == 65)
  local parts = {}
  Patterns("ab=cd", function(a, b) parts[#parts + 1] = a .. (b or "") end)
  assert(table.concat(parts, ",") == "ab,cd,abcd,ab,cd")
  if utf8 then
    Positions("xy", add)
    assert(sum == 309)
  end
  Other({gmatch = function() return ipairs({7}) end}, function(i) assert(i == 1) end)
  return sum .. ":" .. table.concat(parts, ",")
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let aliases = function(source, "Aliases");
  let patterns = function(source, "Patterns");
  let positions = function(source, "Positions");
  if !stripped {
    assert!(aliases.contains("for i, v in enumerate("), "{aliases}");
    assert!(patterns.contains("for part in scan("), "{patterns}");
    assert!(positions.contains("for pos, c in chars("), "{positions}");
    return;
  }
  assert!(aliases.contains("for index, item in "), "{aliases}");
  assert_eq!(
    aliases.matches("for key, value in ").count(),
    2,
    "{aliases}"
  );
  assert_eq!(patterns.matches("for match in ").count(), 2, "{patterns}");
  assert!(!patterns.contains("for match,"), "{patterns}");
  assert!(
    positions.contains("for offset, codepoint in "),
    "{positions}"
  );
  let changed = function(source, "Changed");
  assert!(!changed.contains("for index, item in "), "{changed}");
  assert!(!changed.contains("for key, value in "), "{changed}");
  let changed = function(source, "ChangedByClosure");
  assert!(!changed.contains("for index, item in "), "{changed}");
  assert!(!changed.contains("for key, value in "), "{changed}");
  assert!(positions.starts_with("Positions(text,"), "{positions}");
  let other = function(source, "Other");
  assert!(!other.contains("for match in "), "{other}");
}
