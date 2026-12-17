//! A closed binding belongs to the old closure, even when the next local reuses its slot.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Cache(emit)
    local old
    do
      local t={}
      local a={}
      emit(t, a)
      old=function() return t,a end
    end
    local t={}
    emit(t)
    return old
  end
  function Register(emit)
    local get
    do
      local first={}
      local second={}
      emit(first,second)
      get=function() return first,second end
    end
    local function pick(key) return key or get() end
    local store={}
    emit(store,pick)
    return pick
  end
  function Swap(emit,read)
    local save
    do
      local a={}
      local b={}
      local c={}
      emit(a,b,c)
      save=function(v) if v then b=v end return a,b,c end
    end
    local x,y=read(save)
    local z={}
    emit(x,y,z)
    return save
  end
  function Nested(emit)
    local p,q
    do
      local x={}
      local y={}
      emit(x,y)
      p=function() return x,y end
    end
    do
      local a={}
      local b={}
      emit(a,b)
      q=function() return a,b end
    end
    local name={}
    local tag={}
    emit(name,tag)
    return p,q,name,tag
  end
  function Recursive(emit)
    local old
    do
      local t={}
      local a={}
      emit(t, a)
      old=function() return t,a end
    end
    local function fact(x) if x==0 then return 1 end return x*fact(x-1) end
    return old,fact
  end
  function Remains(emit)
    local see
    local retained=3
    do
      local x=1
      local y=2
      emit(x, y)
      see=function(n) if n then retained=retained+n end return x,y,retained end
    end
    local x={}
    emit(x,see(5))
    local first,second=see()
    return retained,first,second
  end
  function Reset(emit)
    local live=1
    emit(live)
    live=nil
    local fresh
    return live,fresh
  end
"#,
  exercise: r#"
  local log={}
  local function emit(x,y,z)
    log[#log+1]={x,y,z}
  end
  local old=Cache(emit)
  local t,a=old()
  assert(t==log[1][1] and a==log[1][2] and t~=log[2][1])
  local pick=Register(emit)
  assert(pick()==log[3][1] and pick(4)==4 and pick==log[4][2])
  assert(log[4][1]~=log[3][2])
  local save=Swap(emit,function(f)
    local a,b,c=f("updated")
    assert(a==log[5][1] and b=="updated" and c==log[5][3])
    return "next",false,3
  end)
  local p,q,r=save()
  assert(p==log[5][1] and q=="updated" and r==log[5][3])
  assert(log[6][1]=="next" and log[6][2]==false and log[6][3]~=r)
  local first,second,name,tag=Nested(emit)
  local x,y=first()
  local a,b=second()
  assert(x==log[7][1] and y==log[7][2] and a==log[8][1] and b==log[8][2])
  assert(name==log[9][1] and tag==log[9][2] and name~=a and tag~=b)
  local old,fact=Recursive(emit)
  assert(old()==log[10][1] and fact(5)==120)
  local v,a,b=Remains(emit)
  assert(v==8 and a==1 and b==2)
  local a,b=Reset(function(n) assert(n==1) end)
  assert(a==nil and b==nil)
  return v+fact(4)
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in [
    "Cache",
    "Register",
    "Swap",
    "Nested",
    "Recursive",
    "Remains",
  ] {
    let source = body(name);
    for line in source
      .lines()
      .filter_map(|s| s.trim().strip_prefix("local "))
    {
      if let Some((local, value)) = line.split_once(" = ") {
        assert_ne!(local, value, "copied a closed binding in {name}");
      }
    }
  }
  if !stripped {
    assert!(body("Register").contains("local function pick(key)"));
    assert!(body("Register").contains("local store = {}"));
    assert!(body("Swap").contains("local x, y = read(save)"));
    assert!(body("Nested").contains("local name = {}"));
    assert!(body("Recursive").contains("local function fact(x)"));
  }
  let reset = body("Reset");
  assert_eq!(reset.matches(" = nil").count(), 1, "{reset}");
}
