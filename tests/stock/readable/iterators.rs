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
  function Nested(rows, visit)
    for k, row in pairs(rows) do
      for n, v in pairs(row) do
        if v < 0 then v = -v end
        visit(k, row, n, v)
      end
    end
  end
  function Named(data, visit)
    for k, v in pairs(data) do
      local x = v:GetValue()
      visit(k, v, x)
    end
  end
  function AfterEach(data, api, log)
    for _, row in ipairs(data) do log(row) end
    local a, b, c = api:GetContact()
    local x, y = api:GetPoint()
    return a, b, c, x, y
  end
  function AfterNumeric(data, api, log)
    for i = 1, #data do log(data[i]) end
    local a, b, c = api:GetContact()
    local x, y = api:GetPoint()
    return a, b, c, x, y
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
  local row = {first = -7}
  Nested({only = row}, function(k, t, n, v)
    assert(k == "only" and t == row and n == "first" and v == 7)
  end)
  function row:GetValue() return self.first end
  Named({only = row}, function(k, t, v)
    assert(k == "only" and t == row and v == -7)
  end)
  local api = {}
  function api:GetContact() return "a", "b", "c" end
  function api:GetPoint() return 10, 20 end
  for _, run in ipairs({AfterEach, AfterNumeric}) do
    local hits = 0
    local a, b, c, x, y = run({2, 5}, api, function(n) hits = hits + n end)
    assert(hits == 7 and a .. b .. c == "abc" and x == 10 and y == 20)
  end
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
  let nested = function(source, "Nested");
  assert!(
    nested.contains("for key_a, value_a in pairs(")
      && nested.contains("for key_b, value_b in pairs(value_a)")
      && nested.contains("value_b = -value_b"),
    "{nested}"
  );
  let named = function(source, "Named");
  assert!(
    named.contains("for key_a, value_a in pairs(")
      && named.contains("local value = value_a:GetValue()"),
    "{named}"
  );
  for name in ["AfterEach", "AfterNumeric"] {
    let part = function(source, name);
    assert!(part.contains("local point_1, point_2 ="), "{part}");
    assert!(
      part.contains("local contact_1, contact_2, contact_3 ="),
      "{part}"
    );
  }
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
