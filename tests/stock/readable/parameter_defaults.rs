//! Defaulting an argument can preserve its role and change its identity.
use super::Case;

pub(super) const CASE: Case = Case {
  program: r#"
  function Join(xs, sep)
    sep = sep or ","
    return table.concat(xs, sep)
  end
  function Find(s, pat, pos)
    pat = pat or "x"
    pos = pos or 1
    return string.find(s, pat, pos)
  end
  function Default(v)
    if v == nil then v = 5 end
    return { tries = v }
  end
  function After(t, sep)
    touch()
    sep = sep or ","
    return table.concat(t, sep)
  end
  function Rebind(t, x)
    x = x or 1
    t.n = x
    x = 0
    return t, x
  end
  function Change(s)
    s = s or ""
    local function change() s = "write" end
    return string.lower(s), change
  end
  Handler = {}
  function Handler.new(t, x)
    local o = { x = x }
    setmetatable(o, t)
    t.__index = t
    return o
  end
  function Handler.from(t)
    t = t or {}
    t.__index = t
    return setmetatable({}, t)
  end
  function Handler.view(t) return setmetatable({}, { __index = t }) end
  function Handler.copy(t)
    t.__index = t
    return setmetatable({}, t), self
  end
"#,
  exercise: r#"
  local n = 0
  touch = function() n = n + 1 end
  self = 7
  assert(Join({"a", "b"}, false) == "a,b" and Join({"a", "b"}, "") == "ab")
  assert(Find("abx") == 3 and Find("xyx", nil, 2) == 3)
  assert(Default().tries == 5 and Default(false).tries == false)
  assert(After({"a", "b"}) == "a,b" and n == 1)
  local t, x = Rebind({}, false)
  assert(t.n == 1 and x == 0)
  local text, change = Change("MiXeD")
  assert(text == "mixed")
  change()
  Handler.flag = true
  local obj = Handler:new(17)
  assert(getmetatable(obj) == Handler and obj.flag and obj.x == 17)
  assert(Handler.from({ flag = 1 }).flag == 1)
  assert(Handler.view({ flag = 2 }).flag == 2)
  local copy, global = Handler.copy({ flag = 3 })
  assert(copy.flag == 3 and global == 7)
  return obj.x
"#,
  inspect: |source, stripped| {
    let check = |part: &str| assert!(source.contains(part), "missing {part}\n{source}");
    if stripped {
      check("Join(items, separator)");
      check("Find(text, pattern, init)");
      check("Default(tries)");
      check("After(items, arg2)");
      check("Rebind(arg1, arg2)");
      check("Change(arg1)");
      check("function Handler:new(x)");
      check("self.__index = self");
      check("function Handler.from(prototype)");
      check("function Handler.view(fallback)");
      check("function Handler.copy(prototype)");
    } else {
      check("Join(xs, sep)");
      check("Find(s, pat, pos)");
      check("function Handler.new(t, x)");
    }
  },
};
