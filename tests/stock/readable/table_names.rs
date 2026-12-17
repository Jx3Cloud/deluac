//! Name table initializers at their final store, even when registers are reused.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Grouped(emit)
    do
      local origin={x=0,y=0}
      emit(origin)
    end
    do
      local target={x=1,y=2}
      emit(target)
    end
    local options={width=1, height=2}
    emit(options)
    return options
  end
  function Lists(emit)
    do
      local values={2,4,6}
      emit(values)
    end
    local primes={2,3,5}
    emit(primes)
    return primes
  end
  function Mixed(emit)
    do
      local left={1,a=1,3}
      emit(left)
    end
    do
      local right={a=1,2,b=3,4}
      emit(right)
    end
    local rest={}
    rest.key="yes"
    emit(rest)
    return rest
  end
  function Neighbor(emit)
    do
      local a={x=1}
      local b={y=2}
      emit(a,b)
    end
    local c,d={z=3},{w=4}
    emit(c,d)
    return c,d
  end
  function OldName(emit)
    local saved
    do
      local previous={}
      local value={}
      emit(previous,value)
      saved=function() return previous,value end
    end
    local flags={active=1, pinned=2, shared=4}
    local user={id=3, flags=flags}
    emit(flags,user)
    return saved, user
  end
  function Reordered(emit)
    local save
    do
      local a={}
      local b={}
      emit(a,b)
      save=function()return a,b end
    end
    local b={}
    local a={}
    emit(b,a)
    return a,b,save
  end
  function Computed(emit, input)
    do
      local first={ a=input(), b=1 }
      emit(first)
    end
    local second={ [input()]=input(), ok=true }
    emit(second)
    return second
  end
  function Late(emit)
    do
      local color={r=255, g=255}
      color.b=1
      emit(color)
    end
    local point={x=0,y=1}
    point.z=2
    emit(point)
    return point
  end
  function First(emit)
    do
      local point,level={x=3},1
      emit(point,level)
    end
    local done,items={},{}
    emit(done,items)
    return done,items
  end
  function Save(emit)
    local saved
    do
      local unused,label=nil,{x=1}
      emit(unused,label)
      saved=function() return unused,label end
    end
    do
      local name={a=1}
      emit(name)
    end
    emit(saved())
  end
  function Plain(emit)
    do
      local empty,tag=nil,{x=1}
      emit(empty,tag)
    end
    do
      local name={a=1}
      emit(name)
    end
  end
  function Modified(emit)
    local a={}
    emit(a)
    a=7
    local b={a}
    emit(a,b)
  end
  function Another(emit)
    do
      local a={}
      emit(a)
    end
    local n,row=7,{"my"}
    emit(n,row)
  end
  function Earlier(emit,...)
    do
      local waiting
      local options={name="hello"}
      emit(waiting,options)
    end
    do
      local ready={id=2}
      emit(ready)
    end
  end
  function Updated(emit,get,...)
    local f
    do
      local x,y=nil,{left=3}
      x=get(x)
      emit(x,y)
      f=function() return y,x end
    end
    local t,u={},{}
    emit(t,u)
    return f()
  end
  function Sparse(emit,...)
    local f
    do
      local unused,y
      f=function() return y end
    end
    emit(f())
  end
  function Delegate()
    local run
    do
      local process
      process=function(v) return v+1 end
      run=function(v) return process(v) end
    end
    local extra={name="new"}
    return run,extra
  end
"#,
  exercise: r#"
  local function emit(...) end
  local opts=Grouped(emit)
  assert(opts.width==1 and opts.height==2)
  assert(Lists(emit)[3]==5)
  assert(Mixed(emit).key=="yes")
  local c,d=Neighbor(emit)
  assert(c.z==3 and d.w==4)
  local saved,user=OldName(emit)
  local previous,value=saved()
  assert(user.flags.pinned==2 and user.flags~=previous and user~=value)
  local a,b,read=Reordered(emit)
  local first,second=read()
  assert(a~=first and b~=second and a~=b)
  local i=0
  local t=Computed(emit,function() i=i+1 return i end)
  assert(i==3 and t[2]==3 and t.ok)
  assert(Late(emit).z==2)
  local done,items=First(emit)
  assert(done~=items)
  local log={}
  local function record(...)
    log[#log+1]={n=select('#',...),...}
  end
  Save(record)
  Plain(record)
  Modified(record)
  Another(record)
  Earlier(record,42)
  assert(#log==11)
  assert(log[1].n==2 and log[1][1]==nil and log[1][2].x==1)
  assert(log[2][1].a==1 and log[3][2]==log[1][2] and log[3][1]==nil)
  assert(log[4].n==2 and log[4][1]==nil and log[5][1].a==1)
  assert(type(log[6][1])=="table" and log[7][1]==7 and log[7][2][1]==7)
  assert(log[9][1]==7 and log[9][2][1]=="my")
  assert(log[10][1]==nil and log[10][2].name=="hello" and log[11][1].id==2)
  local first,second=Updated(emit,function(v) assert(v==nil) return 8 end)
  assert(first.left==3 and second==8)
  Sparse(function(...) assert(select('#',...)==1 and (...)==nil) end)
  local run,extra=Delegate()
  assert(run(5)==6 and extra.name=="new")
  return "ok"
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  if stripped {
    return;
  }
  for (name, names) in [
    ("Grouped", &["origin", "target", "options"][..]),
    ("Lists", &["values", "primes"]),
    ("Mixed", &["left", "right", "rest"]),
    ("Neighbor", &["a", "b", "c", "d"]),
    ("OldName", &["previous", "value", "flags", "user"]),
    ("Computed", &["first", "second"]),
    ("Late", &["color", "point"]),
    ("First", &["point"]),
  ] {
    let part = function(source, name);
    for local in names {
      assert!(part.contains(&format!("local {local} = {{")), "{part}");
    }
  }
  let swapped = function(source, "Reordered");
  for name in ["a", "b"] {
    assert_eq!(
      swapped.matches(&format!("local {name} = {{")).count(),
      2,
      "{swapped}"
    );
  }
  let modified = function(source, "Modified");
  assert!(modified.contains("\n  a = 7\n"), "{modified}");
  for (name, expected) in [
    ("Another", &["local n = 7", "local row = {"][..]),
    (
      "Save",
      &["local unused", "local label = {", "local name = {"],
    ),
    ("Plain", &["local empty", "local tag = {", "local name = {"]),
    (
      "Earlier",
      &["local waiting", "local options = {", "local ready = {"],
    ),
  ] {
    let part = function(source, name);
    for fragment in expected {
      assert!(part.contains(fragment), "{part}");
    }
  }
}
