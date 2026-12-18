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
  function CopyFields(src)
    local output = { kind = "record" }
    output.name = src["display-name"]
    output.active = src.active
    return output
  end
  function ReadOptions(src)
    local record = {}
    record.enabled = src.enabled ~= false
    record.name = src.name
    record.visible = src.visible == nil
    record.kind = src.kind
    record.count = src.count
    record.label = src.label
    record.value = src.value
    return record
  end
  function Defaults(src, fallback)
    local out = {}
    out.name = src.name or fallback
    out.enabled = not src.hidden
    out.tag = src.tag or ""
    return out
  end
  function Meta(src)
    local out = {}
    out.more = { name = src.name or "guest", ok = src.ok }
    out.ready = src.ready
    return out
  end
  function Gate(src, fallback)
    local out = {}
    out.val = src.allowed and src.value or fallback
    out.extra = src.extra
    return out
  end
  function SelfDefault(src)
    local out = {}
    out.ok = src.ok or out
    out.other = src.other
    return out
  end
  function VisibleFields(publish, src)
    local output
    publish(function() return output end)
    output = {}
    output.first = src.a
    output.second = src.b
    return output
  end
  function RepeatedField(src)
    local output = {}
    output.name = src.a
    output.name = src.b
    return output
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
  local reads = {}
  local source = setmetatable({}, { __index = function(t, key)
    reads[#reads + 1] = key
    if key == "display-name" then t.active = false end
    return key, "ignored"
  end })
  local record = CopyFields(source)
  assert(record.kind == "record" and record.name == "display-name" and record.active == false)
  assert(RepeatedField(source).name == "b")
  assert(table.concat(reads, ",") == "display-name,a,b")
  local seen = {}
  local from = setmetatable({}, { __index = function(t, key)
    seen[#seen + 1] = key
    if key == "enabled" then t.name = "changed" return false end
    if key == "visible" then return nil end
    return key, true
  end })
  local opts = ReadOptions(from)
  assert(opts.enabled == false and opts.visible and opts.name == "changed")
  assert(opts.kind == "kind" and opts.count == "count" and opts.label == "label" and opts.value == "value")
  assert(table.concat(seen, ",") == "enabled,visible,kind,count,label,value")
  local order = {}
  local props = setmetatable({}, { __index = function(t, key)
    order[#order + 1] = key
    if key == "name" then t.hidden = true return false end
    if key == "value" then t.extra = 0 return 0 end
    if key == "tag" then return false end
    return key ~= "allowed"
  end })
  local defaults = Defaults(props, "unknown")
  assert(defaults.name == "unknown" and not defaults.enabled and defaults.tag == "")
  local meta = Meta(props)
  assert(meta.more.name == "guest" and meta.more.ok and meta.ready)
  local blocked = Gate(props, "none")
  assert(blocked.val == "none" and blocked.extra == true)
  props.allowed = true
  local open = Gate(props, "none")
  assert(open.val == 0 and open.extra == 0)
  assert(table.concat(order, ",") == "name,tag,name,ok,ready,allowed,extra,value")
  local recursive = SelfDefault({ ok = false, other = 5 })
  assert(recursive.ok == recursive and recursive.other == 5)
  local visible = VisibleFields(function(f) get = f end, setmetatable({}, {
    __index = function(_, key)
      local current = get()
      if key == "a" then
        assert(current.first == nil)
        return "ready"
      end
      return current.first
    end
  }))
  assert(visible == get() and visible.first == "ready" and visible.second == "ready")
  local p = Published(function(f) get = f end, function() return get().name end)
  assert(p == get() and p.child.value == "new")
  assert(output == "xnilx2ab", output)
  return output
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in [
    "Info",
    "Options",
    "Two",
    "CopyFields",
    "ReadOptions",
    "Defaults",
    "Meta",
    "Gate",
  ] {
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
    ("VisibleFields", ".first = "),
    ("RepeatedField", ".name = "),
    ("Published", ".child = {"),
    ("SelfDefault", ".ok = "),
  ] {
    let body = function(source, name);
    assert!(body.contains(write), "{body}");
  }
  if !stripped {
    assert!(info.contains("rev = revision"), "{info}");
  }
}
