//! Keep references live when a nested callback can collect a weak value.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function ScalarCall(f, use)
    local item = f()
    return (use(item))
  end
  function PairCall(f, use)
    local item = f()
    return use(item), 2
  end
  function TailCall(f, use)
    local item = f()
    return use(item)
  end
  function NestedField(f)
    local item = f()
    return item.child.value
  end
  function CheckLive(f, alive)
    local item = f()
    return item and alive()
  end
  function Negated(f, alive)
    local item = f()
    item = not item or alive()
    return item, item
  end
  function Fallback(f, alive)
    local item = f()
    item = item and alive() or 0
    return item, item
  end
  function Tested(f, alive)
    local item = f()
    return (item or false) and alive()
  end
  function Discarded(f, alive)
    local item = f()
    return item and false or alive()
  end
  function Update(f, use)
    local item = f()
    item = use(item)
    return item, item
  end
  function Argument(f, alive, accept)
    local item = f()
    local ok = accept(item and alive() or false)
    return ok, ok
  end
  function Key(f, alive)
    local item = f().value
    local t = {[item and alive()] = 1}
    return t, t
  end
  function Entry(f, alive)
    local item = f()
    return {item and alive()}
  end
  function Compare(f, check)
    local item = f()
    check(item == nil and true)
  end
  function Store(f, alive)
    local item = f()
    flag = item and true
    return flag, alive()
  end
"#,
  exercise: r#"
  local weak=setmetatable({}, {__mode="v"})
  local function make() return {} end
  local function release(item)
    weak[1]=item
    item=nil
    collectgarbage()
    return weak[1]~=nil
  end
  local updated,copy=Update(make,release)
  assert(updated and copy == updated)
  assert(ScalarCall(make,release))
  local live,second=PairCall(make,release)
  assert(live and second==2)
  assert(not TailCall(make,release))
  local function alive()
    collectgarbage()
    return weak[1] ~= nil
  end
  local function create()
    local value = {child=setmetatable({}, {__index=alive})}
    weak[1] = value
    return value
  end
  assert(NestedField(create))
  assert(CheckLive(create,alive))
  local p,q = Negated(create,alive)
  assert(p and q)
  local x,y = Fallback(create,alive)
  assert(x == true and y == true)
  assert(Tested(create,alive))
  assert(Discarded(create,alive))
  local ok,again = Argument(create,alive,function(x) return x end)
  assert(ok and again)
  local t,same = Key(function() return {value=create()} end,alive)
  assert(t == same and t[true] == 1)
  assert(Entry(create,alive)[1])
  Compare(create,function(b) assert(not b and alive()) end)
  local stored,held = Store(create,alive)
  assert(stored and held)
  return "ok"
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in [
    "ScalarCall",
    "PairCall",
    "NestedField",
    "CheckLive",
    "Negated",
    "Entry",
  ] {
    assert!(body(name).contains("local "), "{}", body(name));
  }
  assert!(!body("TailCall").contains("local "), "{}", body("TailCall"));
  if !stripped {
    assert!(body("TailCall").contains("return use((f()))"));
  }
}
