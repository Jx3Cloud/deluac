//! Infer table roles from all visible stores to a fresh local.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function SetOf(values, skip)
    local t = {}
    for _, item in ipairs(values) do t[item] = true end
    if skip then t[skip] = nil end
    return t
  end
  function Index(rows)
    local ids, names = {}, {}
    for _, row in ipairs(rows) do
      ids[row.id] = row
      names[row.name] = row
    end
    return ids, names
  end
  function Mixed(x, flag)
    local t = {}
    t[x.id] = x
    t[x.name] = x
    local s = {}
    s[x] = true
    if flag then s[flag] = x end
    local r = {}
    r[x] = true
    r.n = 1
    return t, s, r
  end
  function Captured(key)
    local t = {}
    t[key] = true
    return function() t.name = key end, t
  end
  function Existing(key, target)
    local t = {}
    t[key] = true
    target.visible = t
    return t, members
  end
  function Replaced(x, y, fallback)
    local t = {}
    t[x.id] = x
    if fallback then t = y end
    return t
  end
  function Named(list, data)
    local vals = {}
    for i=1,#list do vals[i] = list[i] * 2 end
    local t = {}
    for k,v in pairs(data) do t[k] = v end
    return vals, t
  end
  function Iterated(data, list)
    local walk = ipairs
    local a, b = {}, {}
    for i, n in walk(list) do a[i] = n + 1 end
    for k, v in next, data do b[k] = v end
    return a, b
  end
  function UnknownKeys(data, walk, alt)
    local a, b = {}, {}
    for k, v in walk(data) do a[k] = v end
    for k, v in pairs(data) do
      local k = alt
      b[k] = v
    end
    return a, b
  end
"#,
  exercise: r#"
  local first, second = {id = 7, name = "a"}, {id = 8, name = "b"}
  local values = {first, second}
  local set = SetOf(values, second)
  assert(set[first] and set[second] == nil)
  local ids, names = Index(values)
  assert(ids[7] == first and names.b == second)
  local t, s, r = Mixed(first, true)
  assert(t[7] == first and t.a == first and s[true] == first and r.n == 1)
  local setName, seen = Captured(second)
  setName()
  assert(seen.name == second and seen[second])
  local target = {}
  members = "global"
  local v, g = Existing(first, target)
  assert(v == target.visible and v[first] and g == members)
  assert(Replaced(first, second, true) == second)
  local a, b = Named({2, 3}, first)
  assert(a[2] == 6 and b.name == "a")
  a, b = Iterated(second, {2, 3})
  assert(a[1] == 3 and b.id == 8)
  a, b = UnknownKeys({id = 7}, pairs, "k")
  assert(a.id == 7 and b.k == 7)
  return g
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let part = |name| function(source, name);
  if !stripped {
    assert!(part("SetOf").contains("local t = {}"), "{source}");
    return;
  }
  for (f, name) in [
    ("SetOf", "members"),
    ("Index", "byId"),
    ("Index", "byName"),
    ("Existing", "visible"),
    ("Named", "results"),
    ("Named", "entries"),
    ("Iterated", "results"),
    ("Iterated", "entries"),
  ] {
    let body = part(f);
    assert!(body.contains(&format!("local {name} = {{}}")), "{body}");
  }
  for f in ["Mixed", "Captured", "Replaced", "UnknownKeys"] {
    let body = part(f);
    for name in ["members", "byId", "byName", "results", "entries"] {
      assert!(!body.contains(&format!("local {name}")), "{body}");
    }
  }
}
