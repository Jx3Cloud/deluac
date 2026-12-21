//! A local function can take its name from a single operation in its body.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Cell(row)
    local read, write
    local saved = row.ready and row.base
    read = function() return saved end
    write = function(v) saved = v end
    return read, write
  end
  function Access(row)
    local function a(x) row.title = x end
    local function b(t,v) t.label = v end
    local function c(t) return nil ~= t.label end
    local function d(v) return v end
    local function e() end
    return a, b, c, d, e
  end
  function Predicates()
    local function a(v) return type(v) == "string" end
    local function b(v) return "number" == type(v) end
    local function c(v) return v == nil end
    local function d(v) return v == true end
    local function e(v) return false == v end
    return a, b, c, d, e
  end
  function Similar(row, type)
    local function a(v) row.title = v .. "!" end
    local function b(v) return type(v) == "string" end
    local function c(v) return row.label ~= nil end
    local function d(v) return v, nil end
    local function e(v) row.label = v return v end
    return a, b, c, d, e
  end
  function Wrapper(row, output)
    local function original(v) return v.userID end
    local function project(v) return v:Render() end
    local function push(v) output.send(v) end
    local function adjusted(v) return (v:Render()) end
    push(original(row))
    return adjusted(row), project(row)
  end
  function Lazy()
    local function deferred() return require("service.client") end
    return deferred, deferred
  end
  function Export(row, out)
    local function forward(v) return row:format(v) end
    out.label = forward
    return forward(1)
  end
  function Collide(row, module)
    local function pass(v) return row:format(v) end
    local format = module.format
    return pass(format(3))
  end
  function Mutable(row)
    local function pass(v) return row:format(v) end
    local function replace(g) pass = g end
    return function(v) return pass(v) end, replace
  end
  function Opaque(row, field)
    local function extra(v) row.touch(v) return row:format(v) end
    local function multiple(v) return row:format(v), v end
    local function byKey(v) return v[field] end
    return extra, multiple, byKey
  end
"#,
  exercise: r##"
  do
    local get, put = Cell({ready = true, base = 1})
    assert(get() == 1)
    put(false)
    assert(get() == false)
    local record = {}
    local title, label, has, echo, skip = Access(record)
    title("item")
    assert(record.title == "item" and not has(record))
    label(record, false)
    assert(has(record) and echo(record) == record and select("#", skip()) == 0)
    local s, n, missing, yes, no = Predicates()
    assert(s("a") and n(4) and missing(nil) and not missing(false))
    assert(yes(true) and not yes(1) and no(false) and not no(nil))
    local edit, check, present, pair, save = Similar(record, function() return "string" end)
    edit("old")
    assert(record.title == "old!" and check(2) and present(false))
    assert(select("#", pair(8)) == 2 and save(12) == 12 and record.label == 12)
  end
  local sent
  local out = { send = function(v) sent = v end }
  local row = {
    userID = 17,
    Render = function() return 3, false end,
    format = function(self, v) return v + 1 end,
    touch = out.send
  }
  local a, b, c = Wrapper(row, out)
  assert(sent == 17 and a == 3 and b == 3 and c == false)
  local first, second = Lazy()
  assert(first == second)
  assert(Export(row, out) == 2 and out.label(5) == 6)
  assert(Collide(row, {format = function(v) return v * 2 end}) == 7)
  local invoke, replace = Mutable(row)
  assert(invoke(3) == 4)
  replace(function(v) return v * 2 end)
  assert(invoke(3) == 6)
  local extra, multiple, byKey = Opaque(row, "userID")
  assert(extra(8) == 9 and sent == 8)
  local x, y = multiple(2)
  assert(x == 3 and y == 2 and byKey(row) == 17)
  return a, b, c, x, y, sent
"##,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let wrapper = function(source, "Wrapper");
  let names = if stripped {
    ["getUserID", "render_a", "send", "render_b"]
  } else {
    ["original", "project", "push", "adjusted"]
  };
  for name in names {
    assert!(
      wrapper.contains(&format!("local function {name}(")),
      "{wrapper}"
    );
  }
  if !stripped {
    return;
  }
  for (owner, name) in [
    ("Cell", "getValue"),
    ("Cell", "setValue"),
    ("Access", "setTitle"),
    ("Access", "setLabel"),
    ("Access", "hasLabel"),
    ("Access", "identity"),
    ("Access", "noop"),
    ("Predicates", "isString"),
    ("Predicates", "isNumber"),
    ("Predicates", "isNil"),
    ("Predicates", "isTrue"),
    ("Predicates", "isFalse"),
    ("Lazy", "loadClient"),
    ("Export", "label"),
    ("Collide", "format_a"),
  ] {
    let body = function(source, owner);
    assert!(body.contains(&format!("local function {name}(")), "{body}");
  }
  let similar = function(source, "Similar");
  for name in ["setTitle", "isString", "hasLabel", "identity", "setLabel"] {
    assert!(
      !similar.contains(&format!("local function {name}(")),
      "{similar}"
    );
  }
  for owner in ["Mutable", "Opaque"] {
    let body = function(source, owner);
    assert!(!body.contains("local function format"), "{body}");
  }
}
