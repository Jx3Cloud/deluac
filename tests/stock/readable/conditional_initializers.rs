//! A comparison against a literal cannot run an equality metamethod.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function ByKind(kind, before, use)
    before()
    local count
    if kind == "red" then count = 1 else count = 0 end
    use(count)
  end
  function ByFlag(flag, kind, before, use)
    before()
    local label
    if flag and kind ~= "red" then label = "fruit" else label = "other" end
    use(label)
  end
  function ByDefault(kind, supplied, before, use)
    before()
    local value
    if kind == "red" then value = supplied else value = "other" end
    use(value)
  end
  function Compare(a, b, before, use)
    before()
    local result
    if a == b then result = "yes" else result = "no" end
    use(result)
  end
  function Fetch(src, before, use)
    before()
    local result
    if src.kind == "red" then result = "yes" else result = "no" end
    use(result)
  end
"#,
  exercise: r#"
  local got, calls, effects = nil, 0, 0
  local function before()
    calls = calls + 1
  end
  local function use(value)
    got = value
  end
  ByKind("red", before, use)
  assert(got == 1)
  ByKind("green", before, use)
  assert(got == 0)
  ByFlag(true, "green", before, use)
  assert(got == "fruit")
  ByFlag(false, "green", before, use)
  assert(got == "other")
  ByDefault("red", false, before, use)
  assert(got == false)
  ByDefault("red", nil, before, use)
  assert(got == nil)
  local mt = {
    __eq = function()
      effects = effects + 1
      return true
    end,
    __index = function()
      effects = effects + 1
      return "green"
    end
  }
  Compare(setmetatable({}, mt), setmetatable({}, mt), before, use)
  assert(got == "yes" and effects == 1)
  Fetch(setmetatable({}, mt), before, use)
  assert(got == "no" and effects == 2 and calls == 8)
  return calls, effects
"#,
  inspect,
};

fn inspect(source: &str, _: bool) {
  for (name, choice) in [
    ("ByKind", r#" == "red" and 1 or 0"#),
    ("ByFlag", r#" ~= "red" and "fruit" or "other""#),
  ] {
    let part = function(source, name);
    assert!(
      part
        .lines()
        .any(|line| line.trim_start().starts_with("local ") && line.contains(choice)),
      "{part}"
    );
    assert!(!part.contains("if "), "{part}");
  }
  for name in ["ByDefault", "Compare", "Fetch"] {
    let part = function(source, name);
    assert!(part.contains("if "), "{part}");
  }
}
