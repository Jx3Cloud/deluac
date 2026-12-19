//! A short circuit can reach the same list operand on both edges.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Packet(f,x,y)
    return {f(x) or 0, y~=nil and y~="" and nil or f(y)}
  end
  function Put(dest,f,x,y)
    dest.row = {f(x) or 0, y and nil or f(y)}
  end
  function Middle(f,x,y)
    return {x, f(y) and nil or f(x), f(y)}
  end
  function Open(x,gate,...)
    return {x, gate and nil or ..., ...}
  end
  function Tagged(f,x,t,...)
    return {f(x) or 0, name=x, x and nil or x, extra=t.x, ...}
  end
  function Effects(t,y)
    return { t.first or false, t.second and nil or y }
  end
  function More(f,x,gate)
    return { x, gate and nil or f(1), f(2) }
  end
  "#,
  exercise: r##"
  local order = {}
  local function load_pair(x)
    order[#order + 1] = x
    if x == "empty" then return end
    return x, "extra"
  end
  local p = Packet(load_pair, "left", "right")
  assert(p[1] == "left" and p[2] == "right" and p[3] == nil)
  local target = {}
  Put(target, load_pair, "empty", "out")
  assert(target.row[1] == 0 and target.row[2] == "out" and target.row[3] == nil)
  local m = Middle(load_pair, "a", "b")
  assert(m[1] == "a" and m[2] == "a" and m[3] == "b" and m[4] == "extra")
  for _, gate in ipairs({true, false}) do
    local v = Open(10, gate, nil, 8, false)
    assert(v[1] == 10 and v[2] == nil and v[3] == nil and v[4] == 8 and v[5] == false)
  end
  local z = Tagged(function() return false end, "name", {x="extra"}, nil, 7, false)
  assert(z[1] == 0 and z[2] == "name" and z.name == "name" and z.extra == "extra")
  assert(z[3] == nil and z[4] == 7 and z[5] == false)
  local obj = setmetatable({}, {
    __index = function(_, k)
      order[#order + 1] = k
      return k == "second"
    end
  })
  local t = Effects(obj, "chosen")
  assert(t[1] == false and t[2] == "chosen")
  local tail = More(load_pair, 5, true)
  assert(tail[1] == 5 and tail[2] == 1 and tail[3] == 2 and tail[4] == "extra")
  local calls = table.concat(order, "/")
  assert(calls == "left/right/empty/out/b/a/b/first/second/1/2")
  return calls
  "##,
  inspect: |source, _| {
    assert!(!source.contains("__lua_setlist"), "{source}");
    for name in ["Packet", "Put"] {
      let body = function(source, name);
      assert!(
        body.contains("{ ") && !body.contains(" and ") && body.contains(", ("),
        "{body}"
      );
    }
    assert!(function(source, "Open").contains("(...), ..."));
    let tagged = function(source, "Tagged");
    assert!(
      tagged.contains("name = ") && !tagged.contains(" and "),
      "{tagged}"
    );
    let body = function(source, "Effects");
    assert!(
      body.contains(".first") && body.contains(".second"),
      "{body}"
    );
  },
};
