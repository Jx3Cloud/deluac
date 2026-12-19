//! A loop can overwrite an operand even on the first test.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Consume(w, x, read, encode, ...)
    local n, err = w:write(encode({1, x, { ... }}))
    if not n then return err end
    local next = read(function() return w:get() end)
    while true do
      local key, value = next()
      if not key then return false end
      if value == x then w:skip(key)
      else return value end
    end
  end
  function Keep(old, f, replace)
    local last = old
    while true do
      local again, value = f(last)
      if replace then last = value end
      if not again then break end
    end
    return last
  end
  "#,
  exercise: r##"
  local sample = {}
  function sample:get() self.i = self.i + 1; return self.i end
  function sample:write(v) self.first = v; return self.ready, "wait" end
  function sample:skip(k) self.skips = self.skips + k end
  local function encode(t)
    assert(t[1] == 1 and t[2] == "x" and t[3][1] == nil and t[3][2] == "tail")
    return 7
  end
  for _, count in ipairs({0, 1, 3}) do
    local function read(get)
      return function()
        local i = get()
        if i <= count then return i, "x" end
        return i, 24
      end
    end
    sample.i, sample.skips, sample.ready = 0, 0, true
    assert(Consume(sample, "x", read, encode, nil, "tail") == 24)
    assert(sample.first == 7 and sample.i == count + 1)
    assert(sample.skips == count * (count + 1) / 2)
  end
  sample.ready = false
  assert(Consume(sample, "x", nil, encode, nil, "tail") == "wait")
  assert(Keep(8, function(a) assert(a == 8); return false, 1 end, false) == 8)
  assert(Keep(8, function(a) return a < 10, a + 1 end, true) == 11)
  return sample.first .. "/" .. sample.skips
  "##,
  inspect: |source, _| {
    let body = function(source, "Consume");
    assert!(!source.contains("__lua_setlist"), "{body}");
    let (_, iteration) = body.split_once("while true do").expect("iteration");
    assert!(
      iteration.trim_start().starts_with("local ") && !iteration.contains("break"),
      "{body}"
    );
    assert!(body.contains(":write(") && body.contains("{ 1, "), "{body}");
    assert!(
      body.contains("{ ... }") && body.contains(":skip("),
      "{body}"
    );
  },
};
