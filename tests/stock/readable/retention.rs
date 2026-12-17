//! Observe both ends of a local's lifetime through a weak table.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Active(mk)
    local w=setmetatable({}, {__mode="v"})
    local x=mk()
    w[1]=x
    collectgarbage()
    return w[1]~=nil
  end
  function Fresh()
    local w=setmetatable({}, {__mode="v"})
    local x={}
    w[1]=x
    collectgarbage()
    return w[1]~=nil
  end
  function Member(mk)
    local w = setmetatable({}, {__mode="v"})
    do
      local item = mk()
      w[1] = item
      collectgarbage()
      if not w[1] then return false end
    end
    collectgarbage()
    return w[1]==nil
  end
  function Field(mk)
    local w = setmetatable({}, {__mode="v"})
    do
      local item = mk().value
      w[1] = item
      collectgarbage()
      if not w[1] then return false end
    end
    collectgarbage()
    return w[1]==nil
  end
  function Closure(mk)
    local w = setmetatable({}, {__mode="v"})
    do
      local item = function() return w end
      w[1] = item
      collectgarbage()
      if not w[1] then return false end
    end
    collectgarbage()
    return w[1]==nil
  end
  function Replace(mk)
    local w=setmetatable({}, {__mode="v"})
    local a=mk()
    w[1]=a
    a=false
    collectgarbage()
    return w[1]==nil
  end
  function Intervening(mk)
    local w=setmetatable({}, {__mode="v"})
    local item=mk()
    w[1]=item
    w[2]=false
    collectgarbage()
    return w[1]~=nil
  end
  function AfterStore(mk,watch)
    local w=setmetatable({}, {__mode="v"})
    local item=mk()
    watch(w,item)
    w[3]=false
    item=false
    collectgarbage()
    return w[1]==nil
  end
  function Temporary(mk)
    local w=setmetatable({}, {__mode="v"})
    w[1]=mk()
    collectgarbage()
    return w[1]==nil
  end
"#,
  exercise: r#"
  local function mk() return {value={}} end
  assert(Active(mk))
  assert(Fresh())
  assert(Member(mk))
  assert(Field(mk))
  assert(Closure(mk))
  assert(Replace(mk))
  assert(Intervening(mk))
  assert(AfterStore(mk,function(w,item) w[1]=item end))
  assert(Temporary(mk))
  return "ok"
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in ["Member", "Field", "Closure"] {
    let body = function(source, name);
    assert!(body.contains("\n  do\n"), "{body}");
    assert!(body.contains("\n  end\n  collectgarbage()"), "{body}");
  }
  if !stripped {
    let body = function(source, "Active");
    assert!(body.contains("local x = mk()"), "{body}");
  }
}
