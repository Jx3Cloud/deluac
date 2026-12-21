//! A bare jump in a Lua 5.1.2 condition can stand in for a literal.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Both(active, enabled, item)
    if active and enabled and true or false then return item end
    return nil
  end
  function Either(active, enabled, check)
    if check(active) or enabled and true or false then return 1 end
    return 2
  end
  function WhenFalse(active, item, check)
    if active or check(item) and false then return active end
    return item
  end
  function WhenTrue(active, item, check)
    if active and (check(item) or true) then return active end
    return item
  end
  function Skipped(active, item, check)
    if active or false and check(item) then return item end
    return active
  end
  function Recheck(active, check, item)
    if (check(active) or false) and item then return item end
    return nil
  end
  function Exclude(a, b, c, check)
    if (a or b) and (c or check(b)) then
    else
      return b
    end
    return a
  end
  function Dispatch(a, b, check)
    if a and true or false then
    elseif check(b) then return b
    end
    return a
  end
  function Reject(a, b)
    if a and (b or false) then return a else return not (true or b) end
  end
  function Accept(a, b)
    if a and (b or false) then return a else return not (false and b) end
  end
  function SelectField(row, a, c)
    local selected
    if row.x or false then selected = a or a ~= c or nil
    else selected = false and a end
    return selected
  end
  function Retain(active, enabled, item)
    item = active == enabled and item
    return item
  end
"#,
  exercise: r#"
  local log = ""
  local function check(v)
    log = log .. tostring(v)
    return v, "extra"
  end
  for _, active in ipairs({false, true, 0}) do
    for _, enabled in ipairs({false, true, "value"}) do
      log = ""
      assert(Both(active, enabled, 7) == (active and enabled and 7 or nil))
      assert(Either(active, enabled, check) == ((active or enabled) and 1 or 2))
      assert(WhenFalse(active, enabled, check) == (active or enabled))
      assert(WhenTrue(active, enabled, check) == (active or enabled))
      assert(Skipped(active, enabled, check) == (active and enabled))
      assert(Recheck(active, check, enabled) == (active and enabled or nil))
      assert(log == tostring(active) .. tostring(enabled) .. tostring(active), log)
      log = ""
      local value = Exclude(active, enabled, false, check)
      if (active or enabled) and enabled then
        assert(value == active)
      else
        assert(value == enabled)
      end
      assert(log == ((active or enabled) and tostring(enabled) or ""))
      log = ""
      assert(Dispatch(active, enabled, check) == (active or enabled or active))
      assert(log == (active and "" or tostring(enabled)))
      assert(Retain(active, enabled, "v") == (active == enabled and "v"))
    end
  end
  assert(Reject(nil, true) == false)
  assert(Accept(nil, true) == true)
  assert(Reject(3, true) == 3)
  assert(Accept(3, true) == 3)
  assert(SelectField({}, 3, nil) == false)
  assert(SelectField({ x = 1 }, 3, nil) == 3)
  assert(Retain(nil, nil, nil) == nil)
  assert(Retain(nil, false, nil) == false)
  return log
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  let (first, second, third) = if stripped {
    ("arg1", "arg2", "callback")
  } else {
    ("active", "item", "check")
  };
  for name in [
    "Both",
    "Either",
    "WhenFalse",
    "WhenTrue",
    "Skipped",
    "Recheck",
    "Dispatch",
  ] {
    let part = body(name);
    assert!(!part.contains("true") && !part.contains("false"), "{part}");
  }
  for name in ["WhenFalse", "WhenTrue"] {
    let part = body(name);
    let call = format!("{third}({second})");
    assert!(part.contains(&format!("if {first} then")), "{part}");
    assert_eq!(part.matches(&call).count(), 1, "{part}");
    assert!(part.lines().any(|line| line.trim() == call), "{part}");
  }
  let skipped = body("Skipped");
  assert!(!skipped.contains(&format!("{third}(")), "{skipped}");
  if stripped {
    assert!(
      skipped.starts_with("Skipped(arg1, arg2, _arg3)"),
      "{skipped}"
    );
    assert!(!skipped.contains("arg3("), "{skipped}");
  }
  for name in ["Exclude", "Dispatch"] {
    let part = body(name);
    assert_eq!(part.matches("if ").count(), 1, "{part}");
    assert_eq!(part.matches("return ").count(), 2, "{part}");
  }
  assert!(!body("SelectField").contains("false and"), "{source}");
  assert!(body("Retain").contains(" and "), "{source}");
}
