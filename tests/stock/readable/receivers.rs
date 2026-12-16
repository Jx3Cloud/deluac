//! Distinguish sibling methods from unrelated callbacks on stripped tables.
use super::Case;

pub(super) const CASE: Case = Case {
  program: r#"
  local Meter = {}
  Meter.__index = Meter
  function Meter.load(options) return options.amount end
  function Meter:get() return self.amount end
  function Meter:set(n) self.amount = n end
  function Meter:twice() return 2 * self:get() end
  function Meter:reset() self:set(0) end
  function Meter.visit(other) return other:unrelated() end
  function Meter.conflict(other)
    other:set(1)
    return self
  end
  function Meter.replace(other)
    other = setmetatable({ amount = 5 }, Meter)
    other.amount = 8
    return other:get()
  end
  function Meter.change(x, y)
    x, y = setmetatable({ amount = y }, Meter), x
    return x:get(), y
  end
  function Meter:pass(...) return self:get(), ... end
  function Meter:check(i) return self:constant(i) end
  function Meter.constant(_, i) return i end
  local Stream = {}
  function Stream:next() return self.buffer:read() end
  function Stream:read() return self:next() end
  function Stream:output(n) self.width = n end
  function Stream.callback(job) return job:get() end
  function Stream:start() return self.buffer end
  local initial = Stream:start()
  function Stream.record(x) return { self = x } end
  function Example() return Meter, Stream, initial end
"#,
  exercise: r#"
  local m, stream, initial = Example()
  assert(initial == nil and stream.record(7).self == 7)
  local instance = setmetatable({ amount = 9 }, m)
  assert(instance:twice() == 18)
  assert(instance:pass() == 9)
  assert(select('#', instance:pass(3, nil, 7)) == 4)
  instance:reset()
  assert(instance:get() == 0)
  assert(m.load({ amount = 12 }) == 12 and m.replace() == 8)
  local n, old = m.change(instance, 3)
  assert(n == 3 and old == instance)
  assert(instance:check(27) == 27)
  local before = self
  self = "global"
  assert(m.conflict(instance) == "global" and instance:get() == 1)
  self = before
  local source = { read = function() return 42 end }
  local obj = setmetatable({ buffer = source }, { __index = stream })
  assert(obj:read() == 42 and stream.callback(instance) == 1)
  return "ok"
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let check = |part: &str| assert!(source.contains(part), "missing {part}\n{source}");
  if !stripped {
    check("function Meter:set(n)");
    check("function Meter.load(options)");
    check("function Stream:output(n)");
    return;
  }
  for part in [
    "prototype.__index = prototype",
    "function prototype:set(amount)",
    "function prototype:get()",
    "function prototype:twice()",
    "return 2 * self:get()",
    "function prototype:reset()",
    "function prototype:pass(...)",
    "return self:get(), ...",
    "function prototype:check(",
    "function prototype.load(",
    "function prototype.visit(",
    "function prototype.conflict(",
    "function prototype.replace(",
    "function prototype.change(",
    "function prototype.constant(",
  ] {
    check(part);
  }
  for suffix in [
    ":read",
    ":next",
    ":start",
    ".output",
    ".callback",
    ".record",
  ] {
    let found = source.lines().any(|line| {
      line
        .strip_prefix("function ")
        .and_then(|decl| decl.split_once('('))
        .is_some_and(|(name, _)| name.ends_with(suffix))
    });
    assert!(found, "missing declaration {suffix}\n{source}");
  }
}
