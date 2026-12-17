//! Track result positions of direct library calls and respect single-result parentheses.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Multi(obj, v)
    local a,b,c={}, {}, {}
    table.insert(a,v)
    table.insert(b,v)
    table.insert(c,v)
    local items = obj.items
    return items,a,b,c
  end
  function MultiParts(x)
    local a,b={},{}
    table.insert(a, "")
    table.insert(b, "")
    local t = x.parts
    return table.concat(a),table.concat(b),t
  end
  function Shadow(s)
    local a = string.sub(s,1,1)
    local b = string.sub(s,2,2)
    local f = s.substring
    return f,a,b
  end
  function Scoped(items, emit)
    do
      local list={}
      local more={}
      table.insert(list,1)
      table.insert(more,2)
      emit(list, more)
    end
    do
      local list={}
      table.insert(list,3)
      emit(list)
    end
    local result=items.items
    return result
  end
  function Substitute(a,b)
    local s,n=string.gsub(a,b,"")
    return s,n
  end
  function Single(a,b)
    local s,n=(string.gsub(a,b,""))
    return s,n
  end
  function Extract(s)
    local n=string.len(s)
    local v=tonumber(s)
    local t=type(v)
    return n,v,t
  end
  function Arguments(...)
    local n=select('#',...)
    local first=select(1,...)
    return n,first
  end
  function Caller(s)
    local f,err=loadfile(s)
    return f,err
  end
  function Collision(io)
    local f,err=io.open("x")
    return f,err
  end
  function SameName(string, s)
    local result,n=string.gsub(s,"a","")
    return result,n
  end
  function Colon(s)
    local r,n=s:gsub("a","")
    return r,n
  end
  function Record(s, out)
    local v=tostring(s)
    out.id=v
    return v
  end
  function ID(s,object)
    local v=tostring(s)
    local t = object.text
    return t,v
  end
  function Combo(s,e)
    local x,n = string.gsub(s,"x","")
    local y = type(e)
    local z = table.concat({x,y})
    return x,n,y,z
  end
  function Group(v,x)
    local n, x, k = type(v), string.gsub(x,"a","")
    return n,x,k
  end
  function Grab(v)
    local a,b = math.modf(v)
    local h = getmetatable(v)
    local p=string.match(tostring(a),"%d+")
    return a,b,h,p
  end
  function Co(f)
    local c=coroutine.create(f)
    local s=coroutine.status(c)
    local a,b=coroutine.resume(c)
    return s,a,b
  end
  function Fields(xs)
    local file, err = io.open(xs)
    return file,err
  end
  function Template(template, s)
    local value = string.format(template, s)
    local out = string.upper(value)
    local r = string.reverse(out)
    local u = string.sub(r,1,3)
    return value,out,r,u
  end
  function SelectTwo(...)
    local first,n = select(1,...)
    return first,n
  end
  function Hidden(s, fake)
    local string = fake
    local x, y=string.gsub(s,"a","b")
    return x,y
  end
  function Alias(read)
    local s = read()
    local f = string.gsub
    local t,n = f(s,"e","x")
    return t,n
  end
  function Captured(s)
    local x,n = string.gsub(s,"a","")
    return function() return x,n end
  end
  function Reassign(s)
    local result = type(s)
    local initial = result
    result = s()
    return initial,result
  end
  function Clash(data)
    local v=type(data)
    return v,kind
  end
"#,
  exercise: r#"
  local x,n=Substitute("aba","a")
  assert(x=="b" and n==2)
  local s,k=Single("aba","a")
  assert(s=="b" and k==nil)
  local len, num, t = Extract("42")
  assert(len==2 and num==42 and t=="number")
  local count, item=Arguments(false, nil,4)
  assert(count==3 and item==false)
  local old=loadfile
  loadfile=function(path) return false,path end
  local f,err=Caller("demo")
  loadfile=old
  assert(f==false and err=="demo")
  local fake={open=function() return 1,2 end,gsub=function() return 4,5 end}
  local a,b=Collision(fake)
  assert(a==1 and b==2)
  a,b=SameName(fake,"abc")
  assert(a==4 and b==5)
  a,b=Colon(fake)
  assert(a==4 and b==5)
  local out={}
  assert(Record(false,out)=="false" and out.id=="false")
  a,b=ID(6,{text="ready"})
  assert(a=="ready" and b=="6")
  local q,w,e,r=Combo("xyx",{})
  assert(q=="y" and w==2 and e=="table" and r=="ytable")
  a,b,k=Group(123,"aaa")
  assert(a=="number" and b=="" and k==3)
  local i,j,h,m=Grab(12.25)
  assert(i==12 and j==0.25 and m=="12")
  local status,ok,v=Co(function() return nil,6 end)
  assert(status=="suspended" and ok and v==nil)
  local lib=io
  io=fake
  a,b=Fields("path")
  io=lib
  assert(a==1 and b==2)
  q,w,e,r=Template("[%s]","x")
  assert(q=="[x]" and w=="[X]" and e=="]X[" and r==e)
  a,b=SelectTwo(5,6)
  assert(a==5 and b==6)
  a,b=Hidden("data",fake)
  assert(a==4 and b==5)
  a,b=Alias(function() return "here" end)
  assert(a=="hxrx" and b==2)
  a,b=Captured("aaa")()
  assert(a=="" and b==3)
  a,b=Reassign(function() return 4 end)
  assert(a=="function" and b==4)
  kind = 6
  a,b=Clash(0)
  assert(a=="number" and b==kind)
  local original = {}
  local items,first,second,third = Multi({items=original},"ok")
  assert(items==original and first~=second and second~=third)
  assert(first[1]=="ok" and second[1]=="ok" and third[1]=="ok")
  local u,v,w = MultiParts({parts=7})
  assert(u=="" and v=="" and w==7)
  local f,g,h = Shadow("ab")
  assert(f==nil and g=="a" and h=="b")
  local log=""
  assert(Scoped({items=7},function(t,y)
    log=log..t[1]..(y and y[1] or "")
  end) == 7 and log=="123")
  return q
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  if !stripped {
    assert!(source.contains("local s, n = string.gsub("));
    return;
  }
  let body = |name| function(source, name);
  for line in [
    "local result, replacements = string.gsub(",
    "local length = string.len(",
    "local number = tonumber(",
    "local kind = type(",
    "local count = select(",
    "local chunk, err = loadfile(",
    "local integer, fraction = math.modf(",
    "local thread = coroutine.create(",
    "local ok, result = coroutine.resume(",
    "local file, err = io.open(",
    "local id = tostring(",
    "local text = arg2.text",
    "local joined = table.concat(",
    "local formatted = string.format(",
    "local uppercase = string.upper(formatted)",
    "local reversed = string.reverse(uppercase)",
    "local substring = string.sub(reversed,",
  ] {
    assert!(source.contains(line), "missing {line}\n{source}");
  }
  assert!(body("Multi").contains("return items, items_2, items_3, items_4"));
  assert!(body("MultiParts").contains("table.concat(parts_2), table.concat(parts_3), parts"));
  assert!(body("Shadow").contains("return substring, substring_2, substring_3"));
  assert!(!source.contains("_2_2"));
  assert!(!body("Single").contains("replacements"));
  assert!(!body("SelectTwo").contains("count"));
  assert!(!body("Collision").contains("file"));
  for name in ["SameName", "Hidden", "Colon"] {
    let part = body(name);
    assert!(!part.contains("replacements"), "{part}");
  }
}
