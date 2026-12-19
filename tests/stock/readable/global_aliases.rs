//! A local can cache a global without hiding a later read or write.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  local enumerate, step = ipairs, next
  function Walk(t, visit)
    for i,v in enumerate(t) do visit(i,v) end
    for k,v in step,t do visit(k,v) end
  end
  function Remember()
    local convert = tostring
    return function(x) return convert(x) end
  end
  function Observe(change)
    local old = lookup
    change()
    return old(), lookup()
  end
  function Nested()
    local old = lookup
    return function() return old(), lookup() end
  end
  function Update(value)
    local old = setting
    setting = value
    return old
  end
  function Replaced(change)
    local old = lookup
    local function swap() old = change end
    return function() return old() end, swap
  end
"#,
  exercise: r#"
  local sum = 0
  Walk({4, 7}, function(k, v) sum = sum + k + v end)
  assert(sum == 28)
  local fmt = Remember()
  assert(fmt(12) == "12")

  lookup = function() return 11 end
  local read = Nested()
  local function change() lookup = function() return 17 end end
  local a, b = Observe(change)
  assert(a == 11 and b == 17)
  a, b = read()
  assert(a == 11 and b == 17)
  setting = 3
  assert(Update(7) == 3 and setting == 7)
  local current, swap = Replaced(function() return 19 end)
  assert(current() == 17)
  swap()
  assert(current() == 19 and lookup() == 17)
  return table.concat({sum, a, b, setting, current(), lookup()}, ",")
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let walk = function(source, "Walk");
  let remember = function(source, "Remember");
  if !stripped {
    assert!(walk.contains(" in enumerate("), "{walk}");
    assert!(walk.contains(" in step,"), "{walk}");
    assert!(remember.contains("local convert = tostring"), "{remember}");
    return;
  }
  assert!(walk.contains("for index, item in ipairs("), "{walk}");
  assert!(walk.contains("for key, value in next,"), "{walk}");
  assert!(remember.contains("local tostring = tostring"), "{remember}");
  for name in ["Observe", "Nested", "Replaced"] {
    let body = function(source, name);
    assert!(!body.contains("local lookup = lookup"), "{body}");
  }
  let update = function(source, "Update");
  assert!(!update.contains("local setting = setting"), "{update}");
}
