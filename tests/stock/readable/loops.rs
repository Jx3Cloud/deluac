//! A post-test loop keeps the iteration's locals alive through the test.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Target(test, log)
    while true do
      log(0)
      if test() then break end
    end
  end
  function Result(test, log)
    while true do
      local x = test()
      log(x)
      if x then break end
    end
  end
  function WithCounter(n, log)
    local i = 0
    while true do
      i = i + 1
      log(i)
      if i >= n then break end
    end
    return i
  end
  function Stop(test, log)
    while true do
      local x = test()
      if x then break end
      log(x)
    end
  end
  function Capture(next, check, save)
    while true do
      local x = next()
      save(function() return x end)
      if check(x) then break end
    end
  end
  function Other(a, test, log)
    while true do
      if test(a) then break end
      log(a)
      if test() then break end
    end
  end
  function Nested(test, log)
    while true do
      local y = test()
      log(y)
      local x = test()
      log(x)
      if not x or y then break end
    end
  end
"#,
  exercise: r#"
  local output = ""
  local function log(x) output = output .. tostring(x) end
  local i = 0
  local function test()
    i = i+1
    assert(i <= 4)
    if i == 1 then return false end
    return i
  end
  Target(test, log)
  assert(i == 2)
  i = 0
  Result(test, log)
  assert(i == 2)
  assert(WithCounter(2, log) == 2)
  i = 0
  Stop(test, log)
  assert(i == 2)
  i = 0
  local saved = {}
  Capture(test, function(x) return x end, function(get) saved[#saved+1] = get end)
  assert(#saved == 2 and saved[1]() == false and saved[2]() == 2)
  i = 0
  Other(7, test, log)
  assert(i == 2)
  i = 0
  Nested(test, log)
  assert(i == 4)
  assert(output == "00false212false7false234", output)
  return output
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in ["Target", "Result", "WithCounter", "Nested"] {
    let body = function(source, name);
    assert!(
      body.contains("repeat\n") && body.contains("until "),
      "{body}"
    );
    assert!(!body.contains("break"), "{body}");
  }
  for name in ["Stop", "Other"] {
    let body = function(source, name);
    assert!(body.contains("while ") && body.contains("break"), "{body}");
  }
  if !stripped {
    let nested = function(source, "Nested");
    assert!(nested.contains("until not x or y"), "{nested}");
    let body = function(source, "Result");
    assert!(
      body.contains("local x = test()") && body.contains("until x"),
      "{body}"
    );
  }
}
