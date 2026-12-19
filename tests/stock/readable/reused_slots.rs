//! Recover initializers before a nested block reuses the next registers.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function BeforeReuse(row, send)
    local value
    value = 3
    send(value)
    do
      local first = row.field
      local second = value
    end
    send(4)
    return value
  end
  function BeforePair(make, send)
    local first, second
    first = 5
    second = first
    send(first)
    do
      local result = make()
      local copy = second
    end
    send(6)
    return first, second
  end
  function BeforeSelection(flag, make, send)
    local value
    if flag then value = "abc" else value = "def" end
    send(value)
    do
      local result = make()
      local copy = value
    end
    send(7)
    return function() return value end
  end
"#,
  exercise: r#"
  do
    local log = ""
    local function send(v) log = log .. v end
    local function make() send("_") end
    local row = setmetatable({}, { __index = make })
    assert(BeforeReuse(row, send) == 3)
    local x, y = BeforePair(make, send)
    assert(x == 5 and y == 5)
    assert(BeforeSelection(true, make, send)() == "abc")
    assert(BeforeSelection(false, make, send)() == "def")
    assert(log == "3_45_6abc_7def_7")
    return log
  end
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let before = function(source, "BeforeReuse");
  let pair = function(source, "BeforePair");
  let choice = function(source, "BeforeSelection");
  for (body, expected) in [
    (before, " = 3"),
    (pair, " = 5"),
    (choice, r#" and "abc" or "def""#),
  ] {
    assert!(
      body
        .lines()
        .any(|line| line.trim_start().starts_with("local ") && line.ends_with(expected)),
      "{body}"
    );
  }
  if !stripped {
    assert!(pair.contains("local second = first"), "{pair}");
  }
}
