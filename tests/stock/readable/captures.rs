//! Keep the upvalues of each iteration tied to the intended locals.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Register(make)
    local last
    local first = {}
    last = make(function(key) first[key] = true end)
    local second = {}
    last = make(function(key) second[key] = true end)
    return first, second, last
  end

  function Link(make)
    local step
    step = make(function(v) return step(v) end)
    local get
    get = make(function(v) return get(v) end)
    return step, get
  end

  function Rebind(row, visit)
    local get
    do
      local value, spare
      visit(value)
      value = row.x
      visit(spare)
      get = function() return value end
    end
    local n, info = 7, { field = row }
    visit(n)
    visit(info)
    return n, info, get()
  end

  function Replace(obj, save, nextValue)
    do
      local x = obj.x
      if x then
        x = 2
        save(function() return x end)
      end
      x = nextValue
    end
    return nextValue
  end

  function Shared(active, save, fallback)
    for i = 1, 3 do
      local x = active
      if x then
        save(function() return x end)
      else
        x = fallback(i)
        save(function() return x, i end)
      end
    end
  end

  function Update(initial, active, replacement, save, emit)
    local x = initial()
    if active then
      x = true
      emit(x)
      save(function() return x end)
    end
    x = replacement
    emit(x)
  end

  function Branches(flag, save)
    local i = 0
    while i < 3 do
      i = i + 1
      local n = i
      if flag then
        local x = n + 1
        save(function() return x end)
      else
        local y = n - 1
        save(function() return y end)
      end
    end
  end

  function Coerce(a, obj)
    return not not (a or obj.x), not not (a and obj.y)
  end

  function Guarded(a, obj, save)
    local count = 0
    while count < 3 do
      count = count + 1
      local i = count
      local x = not not (a or obj.x)
      if x then
        local y = i + 1
        x = y
        save(function() return y, x end)
      end
    end
  end
"#,
  exercise: r#"
  local callbacks = {}
  local function register(f)
    callbacks[#callbacks + 1] = f
    return #callbacks, false
  end
  local first, second, last = Register(register)
  callbacks[1]("x")
  callbacks[2]("y")
  assert(last == 2 and first.x and not first.y and second.y and not second.x)
  local function make(f)
    local n = register(f)
    return function(v) return v + n end
  end
  local a, b = Link(make)
  assert(callbacks[3](1) == a(1) and callbacks[4](1) == b(1) and a(1) ~= b(1))

  local row = { x = "saved" }
  local n, info, savedValue = Rebind(row, function() end)
  assert(n == 7 and info.field == row and savedValue == "saved")

  local saved, trace = {}, ""
  local function save(f) saved[#saved + 1] = f end
  local obj = setmetatable({}, {
    __index = function(_, k)
      trace = trace .. k
      if k == "x" then return 0 end
      return nil
    end
  })
  Replace(obj, save, false)
  assert(saved[1]() == false and trace == "x")
  Replace({}, save, 88)
  assert(#saved == 1)
  local x, y = Coerce("", obj)
  assert(x == true and y == false and trace == "xy")
  x, y = Coerce(nil, obj)
  assert(x == true and y == false and trace == "xyx")
  saved = {}
  Shared(false, save, function(i) return i * 10 end)
  for i = 1, 3 do
    local value, key = saved[i]()
    assert(value == i * 10 and key == i)
  end
  saved = {}
  Shared(0, save, error)
  for i = 1, 3 do assert(saved[i]() == 0) end
  saved = {}
  Branches(true, save)
  Branches(false, save)
  for i = 1, 3 do assert(saved[i]() == i + 1 and saved[i+3]() == i - 1) end
  saved = {}
  Guarded(false, obj, save)
  for i = 1, 3 do
    local left, right = saved[i]()
    assert(left == i + 1 and right == left)
  end
  saved = {}
  Update(function() return 1 end, true, 42, save, function() end)
  assert(saved[1]() == 42)
  assert(trace == "xyxxxx")
  return trace
"#,
  inspect: |source, stripped| {
    let rebind = function(source, "Rebind");
    if !stripped {
      assert!(
        rebind.contains("value, spare")
          && rebind.contains("value = row.x")
          && rebind.contains("return n, info, get()"),
        "{rebind}"
      );
    }
    for name in ["Register", "Link"] {
      let body = function(source, name);
      assert_eq!(body.matches("(function(").count(), 2, "{body}");
      assert!(
        !body.lines().any(|line| {
          let line = line.trim();
          line == "do"
            || line.ends_with(" = nil")
            || (line.starts_with("local ") && line.contains("(function("))
        }),
        "{body}"
      );
    }
    let coerce = function(source, "Coerce");
    assert_eq!(
      coerce.matches("and true or false").count() + coerce.matches("not not ").count(),
      2,
      "{coerce}"
    );
    assert!(
      coerce.contains(" or ") && coerce.contains(" and "),
      "{coerce}"
    );
    for name in ["Replace", "Shared", "Branches", "Guarded"] {
      let body = function(source, name);
      assert!(!body.contains("[1]") && !body.contains("goto "), "{body}");
    }
    for name in ["Branches", "Guarded"] {
      let body = function(source, name);
      assert!(!body.lines().any(|line| line.trim() == "do"), "{body}");
    }
    let guarded = function(source, "Guarded");
    assert!(
      (guarded.contains(") and true or false") || guarded.contains("not not ("))
        && guarded.contains(" or "),
      "{guarded}"
    );
  },
};
