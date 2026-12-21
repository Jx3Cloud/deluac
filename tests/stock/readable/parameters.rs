//! Mark unused generated parameters while keeping the function signature.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Filter(ignored, data, extra, ...)
    return data, ...
  end
  function Capture(used, unused, row)
    return function(key) row[key] = used end
  end
  function Collision(skip, other)
    return _arg1, function() return _arg2 end
  end
  function Writes(out, key, missing, x)
    out[key] = x
  end
  function Branch(flag, value, unused)
    if flag then return value end
  end
  function Empty(a, b)
  end
"#,
  exercise: r##"
  assert(select("#", Filter(1, 2, 3, 4, nil, 6)) == 4)
  local a, b, c, d = Filter(1, 2, 3, 4, nil, 6)
  assert(a == 2 and b == 4 and c == nil and d == 6)
  local row = {}
  Capture(false, true, row)("active")
  Writes(row, "count", 10, 20)
  assert(row.active == false and row.count == 20)
  _arg1, _arg2 = "one", "two"
  local first, read = Collision(4, 5)
  assert(first == "one" and read() == "two")
  assert(select("#", Empty()) == 0)
  assert(select("#", Branch(false, 3, 4)) == 0)
  return Branch(true, 7, 5)
"##,
  inspect: |source, stripped| {
    let body = |name| function(source, name);
    if stripped {
      for signature in [
        "Filter(_arg1, arg2, _arg3, ...)",
        "Capture(arg1, _arg2, arg3)",
        "Collision(_arg1_2, _arg2_2)",
        "Branch(arg1, arg2, _arg3)",
        "Empty(_arg1, _arg2)",
      ] {
        assert!(source.contains(signature), "{signature}\n{source}");
      }
      let writes = body("Writes");
      assert_eq!(writes.matches("_arg").count(), 1, "{writes}");
      assert!(writes.contains("_arg3"), "{writes}");
    } else {
      assert!(
        body("Filter").starts_with("Filter(ignored, data, extra, ...)"),
        "{source}"
      );
      assert!(body("Empty").starts_with("Empty(a, b)"), "{source}");
    }
  },
};
