//! Tie an indexed read to the matching numeric loop and sequence.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Forward(seq)
    for i = 1, #seq do
      local x = seq[i]
      if x then return x, i end
    end
  end
  function Back(seq, f)
    for i = #seq, 1, -1 do
      local v = seq[i]
      f(v, i)
    end
  end
  function Other(a, b)
    for i = 1, #a do
      local x = b[i]
      if x then return x end
    end
  end
  function Table(t)
    local values = t()
    for i = 1, #values do
      local x = values[i]
      if x then return x + values[i] end
    end
  end
  function Nested(rows, f)
    for i = 1, #rows do
      local row = rows[i]
      for j = 1, #row do
        local x = row[j]
        f(row, x, rows[i])
      end
    end
  end
  function Renamed(seq, out)
    for i = 1, #seq do
      local x = seq[i]
      out.current = x
      if x then return x end
    end
  end
  function Replaced(seq, other)
    for i = 1, #seq do
      seq = other
      local x = seq[i]
      if x then return x end
    end
  end
  function Changed(seq, other)
    local function update() seq = other end
    for i = 1, #seq do
      update()
      local x = seq[i]
      if x then return x end
    end
  end
  function Sequential(a, b, f)
    for i = 1, #a do
      local x = a[i]
      f(x)
    end
    for i = 1, #a do
      local x = b[i]
      f(x)
    end
  end
  function Globals(seq)
    for i = 1, #seq do
      local x = seq[i]
      if x then return x, item, items end
    end
  end
"#,
  exercise: r#"
  local x, i = Forward({ false, "found" })
  assert(x == "found" and i == 2)
  local seen = {}
  Back({"a", "b"}, function(v, k) seen[#seen + 1] = v .. k end)
  assert(table.concat(seen) == "b2a1")
  assert(Other({false}, {"other"}) == "other")
  assert(Table(function() return {7} end) == 14)
  local count = 0
  Nested({{"a", "b"}, {"c"}}, function(row, x, again)
    count = count + 1
    assert(row == again and x == string.sub("abc", count, count))
  end)
  assert(count == 3)
  local out = {}
  assert(Renamed({false, 7}, out) == 7 and out.current == 7)
  assert(Replaced({false}, {4}) == 4 and Changed({false}, {6}) == 6)
  Sequential({"c"}, {"d"}, function(v) seen[#seen + 1] = v end)
  assert(table.concat(seen) == "b2a1cd")
  item, items = "element", "sequence"
  local v, a, b = Globals({true})
  assert(v == true and a == item and b == items)
  return table.concat(seen)
"#,
  inspect: |source, stripped| {
    if !stripped {
      assert!(source.contains("function Forward(seq)"));
      assert!(source.contains("local x = seq[i]"));
      return;
    }
    let body = |name| function(source, name);
    for name in ["Forward", "Back", "Table"] {
      let part = body(name);
      assert!(part.contains("local item = items[index]"), "{part}");
    }
    assert!(body("Back").contains("for index = #items, 1, -1 do"));
    assert!(body("Nested").contains("local item_a = items[index_a]"));
    assert!(body("Nested").contains("local item_b = item_a[index_b]"));
    assert!(body("Renamed").contains("local current = items[index]"));
    assert!(body("Globals").contains("local item_a = items_a[index]"));
    assert_eq!(body("Sequential").matches("local item").count(), 1);
    for name in ["Other", "Replaced", "Changed"] {
      let part = body(name);
      assert!(!part.contains("item"), "{part}");
    }
  },
};
