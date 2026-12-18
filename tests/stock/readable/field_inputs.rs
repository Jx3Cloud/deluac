//! Field comparisons and default values can identify stripped arguments.
use super::Case;

pub(super) const CASE: Case = Case {
  program: r#"
  function Find(rows, wanted)
    for _, row in ipairs(rows) do
      if row.id == wanted then return row end
    end
  end
  function Changed(row, before) return before ~= row.kind end
  function Range(row, limit) return row.id < limit end
  function Either(row, a, b) return row.id == a or row.id == b end
  function Many(row, k) return k == row.id or k == row.value end
  function Defaults(t, time, previous)
    t.timeout = time or 30
    t.name = previous or t.name
  end
  function Build(url, opts) return { endpoint = url or "local", options = opts or {} } end
  function Merge(row, a, b) row.mode = a or b end
  function Collide(row, k) return row.id == k, id end
"#,
  exercise: r#"
  local row = { id = 8, name = "a", kind = "b", value = 4 }
  id = 9
  assert(Find({row}, 8) == row and Find({row}, 7) == nil)
  assert(Changed(row, "a") and not Changed(row, "b"))
  assert(Range(row, 10) and Either(row, 0, 8) and Many(row, 4))
  Defaults(row, false)
  assert(row.timeout == 30 and row.name == "a")
  Defaults(row, 0, "other")
  assert(row.timeout == 0 and row.name == "other")
  local a, b = Build(), Build("host", row)
  assert(a.endpoint == "local" and next(a.options) == nil)
  assert(b.endpoint == "host" and b.options == row)
  Merge(row, false, 5)
  local found, saved = Collide(row, 8)
  assert(found and saved == 9)
  return row.mode
"#,
  inspect: |source, stripped| {
    let check = |part: &str| assert!(source.contains(part), "missing {part}\n{source}");
    if stripped {
      check("Find(items, id)");
      check("item.id == id");
      check("Changed(arg1, kind)");
      check("Range(arg1, arg2)");
      check("Either(arg1, arg2, arg3)");
      check("Many(arg1, arg2)");
      check("Defaults(arg1, timeout, name)");
      check("Build(endpoint, options)");
      check("Merge(arg1, arg2, arg3)");
      check("Collide(arg1, arg2)");
    } else {
      check("Find(rows, wanted)");
      check("Changed(row, before)");
      check("Defaults(t, time, previous)");
      check("Build(url, opts)");
    }
  },
};
