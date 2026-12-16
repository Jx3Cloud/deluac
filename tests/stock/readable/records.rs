//! Check which writes may become part of the original table.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  local revision = 8
  function Info(name)
    local t = { name = name }
    t.meta = { rev = revision, tags = { 1, 2 } }
    t.active = false
    return t
  end
  function Options(x, y)
    local t = {}
    t.left = x or 1
    t.right = y or "no"
    return t
  end
  function Update(name)
    local t = { name = name }
    t.name = false
    return t
  end
  function Parent(name, read)
    local t = {}
    t.name = name
    t.inner = { parent = t }
    t.a = read(t)
    t.b = read(t)
    return t
  end
  function Two(src)
    local t = {}
    t.first = src.a
    t.second = src.b
    return t
  end
  function Published(publish, observe)
    local t
    publish(function() return t end)
    t = {}
    t.name = "new"
    t.child = { value = observe() }
    return t
  end
"#,
  exercise: r#"
  local info = Info("lua")
  assert(info.name == "lua" and info.meta.rev == 8 and info.meta.tags[2] == 2)
  assert(info.active == false)
  local options = Options(nil, 0)
  assert(options.left == 1 and options.right == 0)
  assert(Update("x").name == false)
  local output = ""
  local t = Parent("x", function(t)
    assert(t.inner.parent == t)
    output = output .. t.name .. tostring(t.a)
    return 2, 3
  end)
  assert(t.a == 2 and t.b == 2)
  local pair = Two(setmetatable({}, {__index=function(_, k) output = output .. k return k end}))
  assert(pair.first == "a" and pair.second == "b")
  local get
  local p = Published(function(f) get = f end, function() return get().name end)
  assert(p == get() and p.child.value == "new")
  assert(output == "xnilx2ab", output)
  return output
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in ["Info", "Options"] {
    let body = function(source, name);
    assert!(
      body.contains("return {") && !body.contains("local "),
      "{body}"
    );
  }
  let info = function(source, "Info");
  assert!(
    info.contains("meta = {") && info.contains("tags = { 1, 2 }"),
    "{info}"
  );
  for (name, write) in [
    ("Update", ".name = false"),
    ("Parent", ".inner = {"),
    ("Two", ".first = "),
    ("Published", ".child = {"),
  ] {
    let body = function(source, name);
    assert!(body.contains(write), "{body}");
  }
  if !stripped {
    assert!(info.contains("rev = revision"), "{info}");
  }
}
