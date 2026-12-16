//! A local's declaration can move only before its first observable use.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Nested(flag, get, save)
    if flag then
      local apple
      apple = get(1)
      save(function() return apple end)
    else
      local berry
      berry = get(2)
      save(function() return berry end)
    end
  end
  function Direct(flag, get, use)
    if flag then
      local left
      left = get(3)
      use(left)
      use(left)
    else
      local right
      right = get(4)
      use(right)
      use(right)
    end
  end
  function Paired(items, get, save)
    for i = 1, #items do
      local key, value
      key, value = get(i)
      save(function() return key, value end)
    end
  end
  function Recur(flag, save)
    if flag then
      local function left(n)
        if n == 0 then return 1 end
        return 1 + left(n - 1)
      end
      save(left)
    else
      local function right(n)
        if n == 0 then return 2 end
        return 1 + right(n - 1)
      end
      save(right)
    end
  end
  function Existing(flag, save)
    local chosen
    save(function(n) return chosen(n) end)
    if flag then
      chosen = function(n)
        if n == 0 then return 2 end
        return 1 + chosen(n - 1)
      end
    else
      chosen = function(n) return n + 3 end
    end
  end
  function Observable(flag, observe, save)
    if flag then
      local value
      value = observe(function() return value end)
      save(function() return value end)
    end
  end
"#,
  exercise: r##"
  local log = ""
  local function get(n) return n, n + 1 end
  local function use(n) log = log .. n end
  local callbacks = {}
  local function save(f) callbacks[#callbacks + 1] = f end
  Nested(true, get, save)
  Nested(false, get, save)
  Direct(true, get, use)
  Direct(false, get, use)
  assert(log == "3344")
  assert(callbacks[1]() == 1 and callbacks[2]() == 2)
  Paired({1, 2}, get, save)
  local a, b = callbacks[3]()
  local c, d = callbacks[4]()
  assert(a == 1 and b == 2 and c == 2 and d == 3)
  Recur(true, save)
  Recur(false, save)
  assert(callbacks[5](2) == 3 and callbacks[6](2) == 4)
  Existing(true, save)
  Existing(false, save)
  assert(callbacks[7](3) == 5 and callbacks[8](3) == 6)
  local function observe(f)
    assert(f() == nil)
    save(f)
    return 7
  end
  Observable(true, observe, save)
  assert(callbacks[9]() == 7 and callbacks[10]() == 7)
  return log
"##,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let nested = function(source, "Nested");
  let direct = function(source, "Direct");
  let paired = function(source, "Paired");
  let (_, tail) = source.split_once("function Recur(").unwrap();
  let (recursive, rest) = tail.split_once("function Existing(").unwrap();
  let (existing, _) = rest.split_once("function Observable(").unwrap();
  let observable = function(source, "Observable");
  for body in [nested, direct, paired] {
    for line in body
      .lines()
      .map(str::trim_start)
      .filter(|line| line.starts_with("local "))
    {
      assert!(line.contains(" = "), "{body}");
    }
  }
  assert_eq!(
    recursive.matches("local function ").count(),
    2,
    "{recursive}"
  );
  assert!(
    existing
      .lines()
      .any(|l| l.trim_start().starts_with("local ")),
    "{existing}"
  );
  assert!(
    observable
      .lines()
      .any(|l| l.trim_start().starts_with("local ") && !l.contains('=')),
    "{observable}"
  );
  if !stripped {
    assert!(nested.contains("local apple = get(1)"), "{nested}");
    assert!(nested.contains("local berry = get(2)"), "{nested}");
    assert!(direct.contains("local left = get(3)"), "{direct}");
    assert!(direct.contains("local right = get(4)"), "{direct}");
    assert!(paired.contains("local key, value = get(i)"), "{paired}");
    assert!(recursive.contains("local function left(n)"), "{recursive}");
    assert!(recursive.contains("local function right(n)"), "{recursive}");
  }
}
