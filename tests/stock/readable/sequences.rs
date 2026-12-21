//! Use consistent library argument roles for stripped locals without displacing stronger evidence.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Build(data)
    local result = {}
    for i,v in ipairs(data) do result[#result+1] = tostring(v) end
    return table.concat(result, ",")
  end
  function Collect(n)
    local out = {}
    for i=1,n do out[#out+1] = i end
    return out
  end
  function Insert(a, b)
    local t = {}
    table.insert(t,a)
    table.insert(t,b)
    table.sort(t)
    return t
  end
  function Combine(c)
    local t = {}
    table.insert(t,c)
    return table.concat(t)
  end
  function Keep(cfg)
    local t=cfg.headers
    table.insert(t,"x")
    return table.concat(t)
  end
  function Conflict(factory)
    local x=factory()
    if type(x) == "string" then return string.byte(x) end
    return table.concat(x)
  end
  function Separator(read, words)
    local s=read()
    if not s then return end
    return table.concat(words,s)
  end
  function Decode(read)
    local name=read()
    if not name then return end
    local path=read()
    return string.match(name,path),string.find(name,path)
  end
  function Unknown(lib)
    local t = {}
    lib.insert(t,1)
    return lib.concat(t)
  end
  function Double(a, b)
    local x, y={},{}
    table.insert(x, a)
    table.insert(y, b)
    return table.concat(x), table.concat(y)
  end
  function Roles(data)
    local a={}
    for k,v in pairs(data) do a[k]=v end
    return a
  end
  function Rename(read, out)
    local x = {}
    out.headers = x
    table.insert(x, read())
    return table.concat(x)
  end
  function Shadow(t,items)
    local x={}
    table.insert(x,t)
    return x,items
  end
  function Reused(init)
    local x=init()
    table.insert(x,7)
    x=init()
    return table.concat(x)
  end
  function InvertedAppend(v)
    local dst = {}
    dst[1+#dst] = v
    return dst
  end
  function Other(t,v)
    local x = {}
    x[#t+1] = v
    return x
  end
  function Sparse(v)
    local x = {}
    x[#x+4] = v
    return x
  end
  function Scopes(read)
    local a
    do
      local x=read()
      a=string.find(x, "R")
    end
    local b={}
    table.insert(b, a)
    return b
  end
  function PartAndGlobal(c)
    local x={}
    table.insert(x,c)
    return table.concat(x), parts
  end
  function DifferentName(read, emit)
    local t = read()
    emit(t)
    local out = {}
    table.insert(out, t)
    return out
  end
  function Strings(s)
    local pieces={}
    for word in string.gmatch(s,"%w+") do
      pieces[#pieces+1] = word
    end
    return table.concat(pieces,"/")
  end
  function Up(read)
    local x = {}
    local function get() return x end
    table.insert(x,read())
    return table.concat(x),get()
  end
  function Collector()
    local M = {}
    M.__index = M
    function M:push(x)
      self[#self+1] = x
      self.size = #self
      return self
    end
    function M:pair(a,b) return self:push(a):push(b) end
    return setmetatable({},M)
  end
  function Earlier(src, emit)
    local bucket={}
    table.insert(bucket,"item")
    local items=src.items
    emit(items)
    return bucket,items
  end
  function Collision(a)
    local list = {}
    local items = require("m.items")
    table.insert(list,a)
    return items.join(list)
  end
"#,
  exercise: r#"
  assert(Build({"a","b"}) == "a,b")
  local t = Collect(3)
  assert(#t == 3 and t[2] == 2)
  assert(table.concat(Insert("z","a")) == "az")
  assert(Combine("ab") == "ab" and Keep({headers={"a"}}) == "ax")
  assert(Conflict(function() return {"a","z"} end) == "az")
  assert(Conflict(function() return "x" end) == string.byte("x"))
  assert(Separator(function() return "-" end,t) == "1-2-3")
  local n=0
  local function read()
    n=n+1
    return n==1 and "hello" or "ell"
  end
  local a,b,c = Decode(read)
  assert(a == "ell" and b == 2 and c == 4)
  assert(Unknown(table) == "1")
  local first,second = Double("one","two")
  assert(first=="one" and second=="two")
  assert(Roles({ok=7}).ok == 7)
  local out = {}
  assert(Rename(function() return "ok" end,out) == "ok" and out.headers[1] == "ok")
  local values,other = Shadow(3,4)
  assert(values[1] == 3 and other == 4)
  assert(Reused(function() return {} end) == "")
  assert(InvertedAppend(7)[1] == 7)
  assert(Other(t,8)[4] == 8 and Sparse(2)[4] == 2)
  assert(Scopes(function() return "WR" end)[1] == 2)
  parts=8
  local s,g = PartAndGlobal("x")
  assert(s == "x" and g == parts)
  assert(DifferentName(read,function() end)[1] == "ell")
  local words = Strings("first second")
  assert(words == "first/second")
  local text,list=Up(read)
  assert(text=="ell" and list[1]==text)
  local inst = Collector()
  assert(inst:pair("left","right") == inst and inst.size==2 and inst[2]=="right")
  local earlier,field = Earlier({items=3},function() end)
  assert(field == 3 and earlier[1] == "item")
  package.loaded["m.items"] = {join=table.concat}
  assert(Collision("hi") == "hi")
  return words
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  if !stripped {
    assert!(source.contains("function Collect(n)"));
    assert!(source.contains("local result = {}"));
    return;
  }
  let body = |name| function(source, name);
  for name in ["Build", "Combine", "Strings", "Up"] {
    let part = body(name);
    assert!(part.contains("local parts = {}"), "{part}");
  }
  for name in ["Collect", "Insert", "InvertedAppend"] {
    let part = body(name);
    assert!(part.contains("local items = {}"), "{part}");
  }
  for name in ["Conflict", "Unknown", "Reused", "Other", "Sparse"] {
    let part = body(name);
    assert!(part.contains("local value"), "{part}");
  }
  for line in [
    "local headers = arg1.headers",
    "local separator = arg1()",
    "local text = arg1()",
    "local pattern = arg1()",
    "local parts_a = {}",
    "function prototype:push(",
    "self[#self + 1]",
    "local items = arg1.items",
    r#"local items = require("m.items")"#,
  ] {
    assert!(source.contains(line), "missing {line}\n{source}");
  }
}
