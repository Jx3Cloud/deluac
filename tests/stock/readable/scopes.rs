//! Keep initializers inside the block or iteration that owns the register.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Sequences(emit)
    do
      local names={}
      local values={}
      table.insert(names,"x")
      table.insert(values,2)
      emit(names[1],values[1])
    end
    do
      local names={}
      table.insert(names,"y")
      emit(names[1])
    end
    emit("end")
  end
  function Reads(emit,read)
    do
      local t={}
      local a,b=read()
      emit(t,a,b)
    end
    local t={}
    emit(t)
  end
  function Repeated(emit,read)
    for i=1,2 do
      do
        local t={}
        local next=read(i)
        emit(t,next)
      end
      local t={}
      emit(t,i)
    end
  end
  function Watch(emit,read)
    local outside="start"
    local function spy() return outside end
    do
      local t={}
      outside = read()
      local next = read(spy)
      emit(t,next)
    end
    emit(spy())
    return spy
  end
  function Closures(emit)
    local f
    do
      local t={}
      local a={}
      emit(t,a)
      f = function() return t,a end
    end
    local t={}
    emit(t)
    return f
  end
  function Keeps(emit)
    local y
    do
      local t={}
      y={}
      emit(t,y)
    end
    local t={}
    emit(t)
    return y
  end
  function Stages(emit)
    do
      local x={}
      local y={}
      local z={}
      emit(x,y,z)
    end
    do
      local x={}
      local y={}
      local z={}
      emit(x,y,z)
    end
    emit(0)
  end
  function Pairs(rows,emit)
    local i=1
    while i<=#rows do
      local text=rows[i]
      local a,b,s
      if text then a,b,s=string.find(text,"(%u+)") end
      emit(a,b,s)
      i=i+1
    end
  end
  function Expand(list,emit)
    local i=1
    while i<=#list do
      local row=list[i]
      local key,value,rest
      for _,field in ipairs(row) do
        key,value,rest=field:match("(.)(.)(.*)")
        if key then break end
      end
      emit(key,value,rest)
      i=i+1
    end
  end
"#,
  exercise: r#"
  local items={}
  Pairs({"ABC",false,"d"},function(a,b,s) items[#items+1]=s or "-" end)
  assert(table.concat(items,",")=="ABC,-,-")
  local rows={}
  Expand({{"abc"},{},{"xy"}},function(k,v,r)
    rows[#rows+1]=k and (k..v..r) or "empty"
  end)
  assert(table.concat(rows,",")=="abc,empty,xy")
  local data={}
  Sequences(function(key,v)
    data[#data+1]=key..(v or "")
  end)
  assert(table.concat(data,",")=="x2,y,end")
  local first
  Reads(function(t,...)
    if not first then
      assert(select('#',...)==2)
      local x,y=...
      assert(x==false and y==nil)
      first=t
    else
      assert(t~=first and select('#',...)==0)
    end
  end,function() return false,nil,3 end)
  local log={}
  Repeated(function(t,n)
    assert(not log[t])
    log[t]=true
    log[#log+1]=n
  end,function(n) return n*3 end)
  assert(table.concat(log,",")=="3,1,6,2")
  local seen=0
  local spy=Watch(function(t,n)
    if type(t)=="table" then
      assert(n==4)
    else
      assert(t==3)
    end
    seen=seen+1
  end,function(f) return f and f()+1 or 3 end)
  assert(seen==2 and spy()==3)
  local old_t,old_a
  local closure=Closures(function(t,a)
    if a then old_t,old_a=t,a else assert(t~=old_t and t~=old_a) end
  end)
  local t,a=closure()
  assert(t==old_t and a==old_a)
  local y
  local after=Keeps(function(t,m)
    if m then y=m else assert(t~=y) end
  end)
  assert(y and after==y)
  local seen={}
  Stages(function(a,b,c)
    if b then
      assert(a~=b and b~=c and a~=c)
      assert(not seen[a] and not seen[b] and not seen[c])
      seen[a],seen[b],seen[c]=true,true,true
    else
      assert(a==0)
    end
  end)
  return table.concat(data,",")
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in ["Pairs", "Expand"] {
    assert!(
      !body(name).contains(" = nil"),
      "{name} should declare its group on each iteration"
    );
  }
  for (name, count) in [("Sequences", 3), ("Stages", 6)] {
    let initialized = body(name)
      .lines()
      .filter(|line| line.trim_start().starts_with("local ") && line.ends_with(" = {}"))
      .count();
    assert_eq!(
      initialized, count,
      "{name} should initialize every table inside its own block"
    );
  }
  if stripped {
    let sequences = body("Sequences");
    for name in ["items_a", "items_b", "items"] {
      assert_eq!(
        sequences.matches(&format!("local {name} = {{}}")).count(),
        1
      );
    }
  } else {
    assert!(body("Reads").contains("local a, b = read()"));
    assert!(body("Repeated").contains("local next = read(i)"));
    assert!(body("Watch").contains("local next = read(spy)"));
    assert!(!body("Watch").contains("local outside = read()"));
    assert!(body("Pairs").contains("local a, b, s"));
    assert!(body("Expand").contains("local key, value, rest"));
  }
}
