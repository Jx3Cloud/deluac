//! Keep an upvalue snapshot only when the key or value can move the table read.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  local first, second = { id = 1 }, { id = 2 }
  local receiver = first
  local function change()
    receiver = second
    return "id"
  end
  function Store(k, v)
    receiver[k] = v
    receiver[2] = v
    receiver[false] = v
  end
  function BeforeValue(k)
    receiver = first
    ;(receiver)[k] = change()
  end
  function BeforeKey(v)
    receiver = first
    ;(receiver)[change()] = v
  end
  function BeforeField()
    receiver = first
    ;(receiver).early = change()
  end
  function Read()
    receiver = first
    return (receiver)[change()]
  end
  function Natural(k)
    receiver = first
    receiver[k] = change()
  end
  function Buffers() return first, second end
"#,
  exercise: r#"
  local a, b = Buffers()
  Store("name", 3)
  assert(a.name == 3 and a[2] == 3 and a[false] == 3)
  BeforeValue("stored")
  assert(a.stored == "id" and b.stored == nil)
  BeforeField()
  assert(a.early == "id" and b.early == nil)
  assert(Read() == 1)
  BeforeKey(7)
  assert(a.id == 7 and b.id == 2)
  Natural("result")
  if _VERSION == "Lua 5.2" or _VERSION == "Lua 5.3" then
    assert(b.result == "id" and a.result == nil)
  else
    assert(a.result == "id" and b.result == nil)
  end
  return "ok"
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let store = function(source, "Store");
  assert!(!store.contains("do (") && !store.contains(")["), "{store}");
  if !stripped {
    for line in ["receiver[k] = v", "receiver[2] = v", "receiver[false] = v"] {
      assert!(store.contains(line), "{store}");
    }
  }
}
