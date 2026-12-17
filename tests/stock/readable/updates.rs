//! Fold the first update of a fresh local only when the intermediate value is private.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function User(opts, init, emit)
    local name=opts.name
    name=name or init()
    emit(name)
    return name
  end
  function Trim(f, trim, emit)
    local x = f()
    x = trim(x)
    emit(x)
    return x
  end
  function BooleanCall(f, use, emit)
    local flag = not f()
    flag = use(flag)
    emit(flag)
    return flag
  end
  function Lower(f, use)
    local name = f()
    name = name:lower()
    return name, use(name)
  end
  function Repeated(f, use)
    local x = f()
    x = x + x
    use(x)
  end
  function Conditional(f, other, use)
    local x = f()
    x = other or x
    return use(x)
  end
  function Guarded(f, use, save)
    local x = f()
    if not x then x = use() end
    save(function() return x end)
    return x
  end
  function Preserved(f, init, use)
    local x = f()
    x = init(x,function() return x end)
    use(x)
  end
  function Lookup(obj, read)
    local result = read()
    result = obj:set(result)
    return result, result
  end
  function Mutate(f, emit)
    local x=f()
    x=prefix(x)
    emit(x)
    return x
  end
  function Pair(obj, use)
    local x,y=obj.x,obj.y
    y=y or ""
    return use(x,y)
  end
  function Replaced(f, trim, emit)
    local function update(new) trim = new end
    local x = f(update)
    x = trim(x)
    emit(x)
    return x
  end
  function Mask(f, new, emit)
    local x = f()
    x = new or x
    emit(x)
    return x
  end
  function Key(f, use, table)
    local key = f()
    key = table[key]
    use(key)
    return key
  end
  function LookupKey(read, use, get)
    local key = read()
    key = get()[key]
    use(key)
    return key
  end
  function Test(read, use)
    local flag = read()
    flag = not flag
    use(flag)
    return flag
  end
  function Width(read, one, two, three)
    local n = read()
    n = one(n)
    n = two(n)
    n = three(n)
    return n, n
  end
  function Choose(x, make)
    local v = make()
    v = x and v
    return v, v
  end
  function Take(f, read, use)
    local x = read()
    x = f(x)
    use(x)
    return x,x
  end
  function Truth(check, emit)
    local ok = true
    ok = ok and check()
    emit(ok)
    return ok
  end
  function Join(a,b,c,emit)
    local msg = a .. b
    msg = msg .. c
    emit(msg)
    return msg
  end
  function Proxy(a, read, emit)
    local function set(v) a = v end
    local x = read(set)
    x = a[x]
    emit(x)
    return x
  end
"#,
  exercise: r#"
  local events = {}
  local function emit(v) events[#events + 1] = tostring(v) end
  local function fail() error("callback should have been skipped") end
  local function read() emit("read") return 7,nil,3 end
  local function none() emit("none") end
  local function first(...) emit(select('#',...)) return ... end
  local function add(x) return x+1 end
  assert(User({},read,emit) == 7)
  assert(User({name=0},fail,emit) == 0)
  assert(Trim(read,first,emit) == 7)
  local left,right = Lower(function() return "HELLO" end,first)
  assert(left == "hello" and right == left)
  Repeated(read,emit)
  assert(Conditional(read,0,first) == 0)
  local saved
  local function save(f) saved = f end
  assert(Guarded(none,read,save) == 7 and saved() == 7)
  local function init(x,get)
    assert(get() == x)
    save(get)
    return 8
  end
  Preserved(read,init,emit)
  assert(saved() == 8)
  local proxy = setmetatable({}, {__index=function() emit("lookup") return function(_,x) return x end end})
  assert(Lookup(proxy,read) == 7)
  prefix = fail
  assert(Mutate(function() prefix = add return 2 end,emit) == 3)
  assert(Pair({x=2},function(x,y) assert(y=="") return x end) == 2)
  assert(Replaced(function(change) change(add) return 3 end,fail,emit) == 4)
  assert(Mask(read,4,emit) == 4)
  assert(Key(read,emit,{[7]="key"}) == "key")
  assert(LookupKey(read,emit,function() emit("get") return {[7]=88} end) == 88)
  assert(Test(none,emit) == true)
  local a,b = Width(read,add,add,add)
  assert(a == 10 and b == a)
  local v,w = Choose(false,read)
  assert(v == false and w == v)
  local u,z = Take(first,none,emit)
  assert(u == nil and z == nil)
  assert(select('#',Truth(read,emit)) == 1)
  local function part(s)
    return setmetatable({text=s},{__concat=function(x,y) return part("("..x.text..y.text..")") end})
  end
  assert(Join(part("a"),part("b"),part("c"),function(v) emit(v.text) end).text == "((ab)c)")
  assert(Proxy({},function(set) set({k="ok"}) return "k" end,emit) == "ok")
  assert(BooleanCall(none,first,emit))
  return table.concat(events, ",")
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in ["User", "BooleanCall", "Key", "Test", "Truth", "Join"] {
    let part = body(name);
    assert_eq!(part.matches(" = ").count(), 1, "{part}");
  }
  for name in [
    "Trim",
    "Lower",
    "Repeated",
    "Conditional",
    "Preserved",
    "Lookup",
    "Mutate",
    "Replaced",
    "LookupKey",
    "Choose",
  ] {
    let part = body(name);
    assert!(part.matches(" = ").count() > 1, "{part}");
  }
  assert!(body("Join").contains(") .. "));
  assert!(!body("Truth").contains("true and"));
  if !stripped {
    for line in [
      "local name = opts.name or init()",
      "local flag = use(not f())",
      "local key = table[f()]",
      "local flag = not read()",
      "local ok = check()",
      "local msg = (a .. b) .. c",
    ] {
      assert!(source.contains(line), "missing {line}\n{source}");
    }
  }
}
