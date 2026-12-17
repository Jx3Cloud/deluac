//! Weak values expose the lifetime of uncaptured neighbours of a closed binding.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Change()
    local weak=setmetatable({}, {__mode="v"})
    local see
    do
      local item={}
      local retained={}
      weak[1]=item
      weak[2]=retained
      see=function() return retained end
    end
    local next={}
    local other={}
    collectgarbage()
    return weak[1]==nil,weak[2]==see(),next~=other
  end
  function Empty()
    local weak=setmetatable({}, {__mode="v"})
    local see
    do
      local item={}
      local retained={}
      weak[1]=item
      weak[2]=retained
      see=function() return retained end
    end
    local next,other
    collectgarbage()
    return weak[1]==nil,weak[2]==see(),next,other
  end
  function Drop()
    local weak=setmetatable({}, {__mode="v"})
    local see
    do
      local item={}
      local retained={}
      weak[1]=item
      weak[2]=retained
      see=function() return retained,item end
      weak[3]=see
    end
    see=nil
    local next={}
    local other={}
    collectgarbage()
    return weak[1]==nil,weak[2]==nil,weak[3]==nil,next~=other
  end
  function DropWithoutReuse()
    local weak=setmetatable({}, {__mode="v"})
    local see
    do
      local item={}
      local retained={}
      weak[1]=item
      weak[2]=retained
      see=function() return retained,item end
      weak[3]=see
    end
    see=nil
    collectgarbage()
    return weak[1]==nil,weak[2]==nil,weak[3]==nil
  end
  function Pair(both)
    local t=setmetatable({}, {__mode="v"})
    local see
    do
      local a,b=both()
      t[1]=a
      t[2]=b
      see=function() return a end
      t[3]=see
    end
    collectgarbage()
    return t[1]==see(),t[2]==nil,t[3]==see
  end
  function Late(mk,both,watch)
    local w=setmetatable({}, {__mode="v"})
    local f
    do
      local a=mk(1)
      watch(w,a)
      local b,c=both()
      w[1]=a
      w[2]=b
      w[4]=c
      f=function() return b end
      w[3]=f
    end
    collectgarbage()
    return w[1]==nil,w[2]==f(),w[4]==nil
  end
  function Split(mk,both,watch)
    local w=setmetatable({}, {__mode="v"})
    local f
    do
      local a,b=both()
      watch(w,a,b)
      local c=mk(2)
      w[4]=c
      w[1],w[2]=a,b
      f=function() return a end
      w[3]=f
    end
    collectgarbage()
    return w[1]==f(),w[2]==nil,w[4]==nil
  end
"#,
  exercise: r#"
  local a,b,c=Change()
  assert(a and b and c)
  local a,b,c,d=Empty()
  assert(a and b and c==nil and d==nil)
  local a,b,c,d=Drop()
  assert(a and b and c and d)
  local a,b,c=DropWithoutReuse()
  assert(a and b and c)
  local a,b,c=Pair(function() return {},{} end)
  assert(a and b and c)
  local function check(run)
    local a,b,c=run(function(n) return {n} end,function() return {},{} end,
      function(w,a,b) w[1]=a w[2]=b end)
    assert(a and b and c)
  end
  check(Late)
  check(Split)
  return "ok"
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  for name in ["Pair", "Late", "Split"] {
    let body = function(source, name);
    assert!(body.contains("\n  do\n"), "{body}");
    assert!(body.contains("\n  end\n  collectgarbage()"), "{body}");
  }
  if !stripped {
    let pair = function(source, "Pair");
    assert!(pair.contains("local a, b = both()"), "{pair}");
  }
}
