//! Give a running concatenation a name without assuming its result type.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Assemble(parts)
    local result = ""
    for i = 1, #parts do
      result = result .. ":" .. parts[i]
    end
    return result
  end
  function Prefix(prefix, suffix)
    local value = "body"
    if prefix then value = "[" .. value end
    if suffix then value = value .. "]" end
    return value
  end
  function Other(flag)
    local result = "body"
    if flag then result = result .. "!" else result = {} end
    return result
  end
  function Uncertain(start, more)
    local result = start()
    if more then result = result .. "!" end
    return result
  end
  function Replaced(change)
    local result = ""
    local function reset() result = 4 end
    if change then reset() else result = result .. "!" end
    return result
  end
  function Collision(parts)
    local result = "x"
    for i = 1, #parts do
      result = result .. parts[i]
    end
    return result, text
  end
  function Unrelated(flag, f)
    local result = "a"
    if flag then result = f(result) .. "!" end
    return result
  end
  function Push(x, pattern)
    local value = ""
    if x then value = value .. x end
    local a, b = value:find(pattern)
    return a, b
  end
"#,
  exercise: r#"
  assert(Assemble({"a", "b", "c"}) == ":a:b:c")
  assert(Assemble({}) == "")
  assert(Prefix(true, true) == "[body]")
  assert(Prefix(nil, false) == "body")
  assert(Other(true) == "body!" and type(Other(false)) == "table")
  local x = setmetatable({}, { __concat = function() return 7 end })
  assert(Uncertain(function() return x end, true) == 7)
  assert(Replaced(true) == 4 and Replaced(false) == "!")
  local result, observed = Collision({"y"})
  assert(result == "xy" and observed == text)
  assert(Unrelated(true, string.upper) == "A!")
  local proxy = { find = function(_, key) return key, 17 end }
  local wrapper = setmetatable({}, { __concat = function() return proxy end })
  local a, b = Push(wrapper, "search")
  assert(a == "search" and b == 17)
  return result
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  if !stripped {
    assert!(body("Assemble").contains("local result ="), "{source}");
    return;
  }
  for name in ["Assemble", "Prefix"] {
    let part = body(name);
    assert!(
      part.contains("local text =") && part.contains("text = text .."),
      "{part}"
    );
  }
  for name in ["Other", "Uncertain", "Replaced", "Unrelated", "Collision"] {
    let part = body(name);
    assert!(!part.contains("local text ="), "{part}");
  }
  let push = body("Push");
  assert!(
    push.contains("local text =") && !push.contains("start, finish"),
    "{push}"
  );
  assert!(body("Collision").contains(", text\n"), "{source}");
}
