//! Source expectations shared by the embedded and stock VM tests.
pub const PROGRAM: &str = r#"
  function Active(x)
    if x then return true else return true end
  end
  function Equal(x, ...)
    if x == nil then return nil, ... end
    return nil, ...
  end
  function Checked(x)
    if probe(x) then return false else return false end
  end
  function Notify(x)
    if probe(x) == false then return end
  end
  function Step(x)
    if x then end
    if x and probe(1) then end
    if x then else probe(2) end
  end
  function Lookup(x)
    if x.key then return 1 else return 1 end
  end
  function Compare(x, y)
    if x == y then return 1 else return 1 end
  end
  function Results(ok, ...)
    if ok then
      probe(3)
      return produce(...)
    else
      return nil, "failed"
    end
  end
  function Pair()
    probe(4)
    local x, y = nil, nil
    x, y = 1, 2
    use(x, y)
    use(x, y)
  end
  function Entry(a, b)
    local x, y
    x, y = a, b
    use(x, y)
    use(x, y)
  end
  function Identity(x)
    return x and x, x or x
  end
  function Record(a, b)
    local t = {}
    t.first = a
    t.second = b
    return t
  end
"#;

pub const EXERCISE: &str = r##"
  local log = ""
  function probe(x) log = log .. x return x end
  function use(x, y) log = log .. x .. y end
  function produce(...) return nil, false, ... end
  assert(Active(false) and Active(0))
  assert(select("#", Equal(nil)) == 1 and select("#", Equal(false, nil, 3)) == 3)
  assert(Checked(0) == false)
  assert(select("#", Notify(7)) == 0)
  Step(false)
  Step(0)
  local mt = {
    __index = function() return probe(5) end,
    __eq = function() return probe(6) end
  }
  local a, b = setmetatable({}, mt), setmetatable({}, mt)
  assert(Lookup(a) == 1 and Compare(a, b) == 1)
  assert(not pcall(Lookup, nil))
  assert(select("#", Results(false)) == 2)
  assert(select("#", Results(0, nil, 2)) == 4)
  Pair()
  Entry(3, 4)
  assert(log == "0721563412123434", log)
  local x, y = Identity(false)
  assert(x == false and y == false)
  assert(Identity(0) == 0 and Identity(nil) == nil)
  local t = Record(a, false)
  assert(t.first == a and t.second == false and Record(nil, b).second == b)
  return log
"##;

pub fn inspect(source: &str) {
  let function = |name: &str| {
    source
      .split("function ")
      .find(|part| part.starts_with(name))
      .unwrap_or_else(|| panic!("missing function {name}\n{source}"))
  };
  for name in ["Active", "Equal", "Checked"] {
    let body = function(name);
    assert!(
      !body.contains("if ") && body.matches("return ").count() == 1,
      "{body}"
    );
  }
  assert_eq!(function("Checked").matches("probe(").count(), 1);
  assert!(!function("Notify").contains("if "), "{source}");
  for name in ["Lookup", "Compare"] {
    let body = function(name);
    assert!(
      body.contains("do local _ = ") && !body.contains("if "),
      "{body}"
    );
  }
  assert!(!function("Step").contains("then\n  end"), "{source}");
  assert!(!function("Results").contains("else"), "{source}");
  assert!(
    function("Pair")
      .lines()
      .any(|l| l.trim().starts_with("local ") && l.ends_with(" = 1, 2")),
    "{source}"
  );
  assert!(
    function("Entry")
      .lines()
      .any(|l| l.trim().starts_with("local ") && l.contains(" = ")),
    "{source}"
  );
  assert!(
    !function("Identity").contains(" and ") && !function("Identity").contains(" or "),
    "{source}"
  );
  assert!(function("Record").contains("{ first = "), "{source}");
}
