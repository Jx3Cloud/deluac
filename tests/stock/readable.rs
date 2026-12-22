//! Source expectations shared by the embedded and stock VM tests.
#[path = "readable/access.rs"]
mod access;
#[path = "readable/accessors.rs"]
mod accessors;
#[path = "readable/actions.rs"]
mod actions;
#[path = "readable/adjacent.rs"]
mod adjacent;
#[path = "readable/argument_copies.rs"]
mod argument_copies;
#[path = "readable/arm_slots.rs"]
mod arm_slots;
#[path = "readable/bindings.rs"]
mod bindings;
#[path = "readable/booleans.rs"]
mod booleans;
#[path = "readable/callbacks.rs"]
mod callbacks;
#[path = "readable/captured_initializers.rs"]
mod captured_initializers;
#[path = "readable/captures.rs"]
mod captures;
#[path = "readable/choices.rs"]
mod choices;
#[path = "readable/collections.rs"]
mod collections;
#[path = "readable/conditional_initializers.rs"]
mod conditional_initializers;
#[path = "readable/counters.rs"]
mod counters;
#[path = "readable/declarations.rs"]
mod declarations;
#[path = "readable/defaults.rs"]
mod defaults;
#[path = "readable/discarded_results.rs"]
mod discarded_results;
#[path = "readable/distinct_literals.rs"]
mod distinct_literals;
#[path = "readable/exits.rs"]
mod exits;
#[path = "readable/fallbacks.rs"]
mod fallbacks;
#[path = "readable/field_inputs.rs"]
mod field_inputs;
#[path = "readable/global_aliases.rs"]
mod global_aliases;
#[path = "readable/imports.rs"]
mod imports;
#[path = "readable/in_place.rs"]
mod in_place;
#[path = "readable/initializers.rs"]
mod initializers;
#[path = "readable/iterators.rs"]
mod iterators;
#[path = "readable/known_tests.rs"]
mod known_tests;
#[path = "readable/layout.rs"]
mod layout;
#[path = "readable/library.rs"]
mod library;
#[path = "readable/library_aliases.rs"]
mod library_aliases;
#[path = "readable/lifetimes.rs"]
mod lifetimes;
#[path = "readable/list_entries.rs"]
mod list_entries;
#[path = "readable/literal_guards.rs"]
mod literal_guards;
#[path = "readable/literal_jumps.rs"]
mod literal_jumps;
#[path = "readable/literals.rs"]
mod literals;
#[path = "readable/local_values.rs"]
mod local_values;
#[path = "readable/loop_guards.rs"]
mod loop_guards;
#[path = "readable/loop_setup.rs"]
mod loop_setup;
#[path = "readable/loops.rs"]
mod loops;
#[path = "readable/names.rs"]
mod names;
#[path = "readable/negative_guards.rs"]
mod negative_guards;
#[path = "readable/nested_guards.rs"]
mod nested_guards;
#[path = "readable/numeric_loops.rs"]
mod numeric_loops;
#[path = "readable/operands.rs"]
mod operands;
#[path = "readable/optional_values.rs"]
mod optional_values;
#[path = "readable/overwritten.rs"]
mod overwritten;
#[path = "readable/padding.rs"]
mod padding;
#[path = "readable/parameter_defaults.rs"]
mod parameter_defaults;
#[path = "readable/parameters.rs"]
mod parameters;
#[path = "readable/paths.rs"]
mod paths;
#[path = "readable/predicates.rs"]
mod predicates;
#[path = "readable/receivers.rs"]
mod receivers;
#[path = "readable/records.rs"]
mod records;
#[path = "readable/references.rs"]
mod references;
#[path = "readable/releases.rs"]
mod releases;
#[path = "readable/results.rs"]
mod results;
#[path = "readable/retention.rs"]
mod retention;
#[path = "readable/return_copies.rs"]
mod return_copies;
#[path = "readable/reused_slots.rs"]
mod reused_slots;
#[path = "readable/roles.rs"]
mod roles;
#[path = "readable/scoped_exits.rs"]
mod scoped_exits;
#[path = "readable/scopes.rs"]
mod scopes;
#[path = "readable/search.rs"]
mod search;
#[path = "readable/sequences.rs"]
mod sequences;
#[path = "readable/shared_stores.rs"]
mod shared_stores;
#[path = "readable/short_circuit.rs"]
mod short_circuit;
#[path = "readable/string_methods.rs"]
mod string_methods;
#[path = "readable/strings.rs"]
mod strings;
#[path = "readable/table_names.rs"]
mod table_names;
#[path = "readable/tails.rs"]
mod tails;
#[path = "readable/temporaries.rs"]
mod temporaries;
#[path = "readable/terminal_guards.rs"]
mod terminal_guards;
#[path = "readable/text_assembly.rs"]
mod text_assembly;
#[path = "readable/updates.rs"]
mod updates;
#[path = "readable/wrappers.rs"]
mod wrappers;

pub struct Case {
  pub program: &'static str,
  pub exercise: &'static str,
  pub inspect: fn(&str, bool),
}

// These cases export functions to a separate caller. Compiling the
// exercise into the module would add callers to its frame analysis.
pub const MODULES: &[Case] = &[argument_copies::CASE, discarded_results::CASE];

pub const CASES: &[Case] = &[
  Case {
    program: PROGRAM,
    exercise: EXERCISE,
    inspect,
  },
  access::CASE,
  accessors::CASE,
  actions::CASE,
  arm_slots::CASE,
  bindings::CASE,
  booleans::CASE,
  callbacks::CASE,
  captured_initializers::CASE,
  captures::CASE,
  choices::CASE,
  collections::CASE,
  conditional_initializers::CASE,
  optional_values::CASE,
  literal_jumps::CASE,
  counters::CASE,
  declarations::CASE,
  defaults::CASE,
  distinct_literals::CASE,
  exits::CASE,
  fallbacks::CASE,
  field_inputs::CASE,
  global_aliases::CASE,
  imports::CASE,
  iterators::CASE,
  in_place::CASE,
  initializers::CASE,
  layout::CASE,
  library::CASE,
  library_aliases::CASE,
  lifetimes::CASE,
  literal_guards::CASE,
  literals::CASE,
  local_values::CASE,
  overwritten::CASE,
  return_copies::CASE,
  search::CASE,
  list_entries::CASE,
  known_tests::CASE,
  adjacent::CASE,
  loops::CASE,
  loop_guards::CASE,
  loop_setup::CASE,
  names::CASE,
  negative_guards::CASE,
  nested_guards::CASE,
  numeric_loops::CASE,
  operands::CASE,
  padding::CASE,
  parameter_defaults::CASE,
  parameters::CASE,
  paths::CASE,
  predicates::CASE,
  receivers::CASE,
  records::CASE,
  releases::CASE,
  references::CASE,
  results::CASE,
  retention::CASE,
  reused_slots::CASE,
  roles::CASE,
  scoped_exits::CASE,
  scopes::CASE,
  sequences::CASE,
  shared_stores::CASE,
  short_circuit::CASE,
  string_methods::CASE,
  table_names::CASE,
  strings::CASE,
  text_assembly::CASE,
  tails::CASE,
  temporaries::CASE,
  terminal_guards::CASE,
  updates::CASE,
  wrappers::CASE,
];

const PROGRAM: &str = r#"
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
  function Alternatives(a, b, c)
    if check(1, a) then
    elseif check(2, b) then
    elseif check(3, c) then
      probe(4)
    end
  end
  function Accept(a, b, ...)
    if not check(1, a) then return nil, ... end
    if not check(2, b) then return nil, ... end
    return ...
  end
  function Fallback(a, b)
    if check(1, a) then
      return 7, a
    else
      probe(2)
      if check(3, b) then probe(4) end
    end
  end
  function Scope(x)
    if x then return false else
      local v = probe(4)
      keep(function() return v end)
    end
    local v = 9
    return v, get()
  end
  function Truth(x, y, t)
    return (x < y) == true, (x == y) == false, t == true, t or false, t and true, t and x and true or false
  end
  function Disabled(t)
    if true or not t.enabled then return end
    notify(t)
  end
  function Ignore(t, x)
    if false then error("unreachable") end
    if probe(6) and false then error("unreachable") end
    if t then probe(7) elseif x.missing then end
    if x.flag or false then probe(8) end
  end
  function Order(a, b)
    if a < b then else probe(9) end
  end
  function Dispatch(a, b, ...)
    if check(1, a) then return nil, ...
    elseif check(2, b) then return nil, ...
    else probe(3) return ... end
  end
  function Late(x, probe)
    probe(1)
    local value = nil
    value = probe(x)
    return function() return value end
  end
  function Early(x)
    probe(2)
    local value = nil
    value = observe(function() return value end, x)
    return value
  end
  function Both(a, b)
    probe(3)
    local first, second
    first, second = a, b
    return function() return first, second end
  end
  function Mutual(a, b)
    if check(1, a) then probe(3) elseif check(2, b) then probe(3) end
  end
  function Separate(a, b)
    if check(1, a) then probe(3) end
    if check(2, b) then probe(3) end
  end
  function Present(x, y)
    if x == nil then return false else return y end
  end
  function Strict(x, y)
    if x then return true end
    return y
  end
  function Scalar(x, ...)
    if x then return false end
    return (...)
  end
  function Passthrough(x)
    if x ~= nil then return x else return nil end
  end
  function NumberKind(x)
    if x == 0 then return 0 end
    return x
  end
  function Reread(t)
    if t.x ~= nil then return t.x else return nil end
  end
  function Either(x)
    if check(4, x) then probe(5) else probe(5) end
  end
  function Select(a, b, f, ...)
    local result
    if a then return f() elseif b then result = ... else result = f() end
    return result
  end
  function Conditional(a, f)
    local result
    if a then result = f() end
    return result
  end
  function Initialized(a, f)
    local result = f(1)
    if a then result = f(2) end
    return result
  end
  function Captured(a, f)
    local result
    keep(function() return result end)
    if a then result = f() else result = 7 end
    return result
  end
  function FallbackValue(a, b)
    local result
    if a then result = a else result = b end
    return result
  end
  function Finished(f)
    local result = f()
    if result ~= nil then return result else return nil end
    unreachable()
  end
  function Stop(a, b)
    for i = 1, 2 do
      if a then break elseif b then return false else return nil end
      unreachable()
    end
    return 1
  end
  function Continue(a, b)
    if a then
      if b then return 1 end
    else
      return 2
    end
    return probe(3)
  end
  function FalseOrNil(a)
    if a then return false end
    return nil
  end
  function Header(n, get, tick)
    local i = 0
    while i < n do
      if not get(i) then break end
      tick(i)
      i = i + 1
    end
    return i
  end
  function Counter(get, tick)
    local i = 0
    while true do
      if get(i) then
        local z = tick(i)
        i = i + 1
        tick(z)
      else
        break
      end
    end
    return i
  end
  function Inside(get, tick)
    local i = 0
    while true do
      local next = get(i)
      if not next then break end
      tick(next)
      i = i + 1
    end
    return i
  end
  function Inactive(x)
    while check(2, x) and false do unreachable() end
  end
  Registry = {factory = {}}
  function Registry.factory.call(self, key, ...) return self, key, ... end
  function Registry.factory.get(self) return function() return self end end
  function Registry.static(other, self) return self, other end
  function Send(target, ...) return target.call(target, ...) end
  function Swap(first, second, lookup, ...)
    local target = first
    setmetatable(first, {__index = function()
      target = second
      return lookup
    end})
    return target.call(target, ...)
  end
  function Nested(x)
    local function first() return x end
    local function second() return first() end
    if x then
      function Read() return second() end
    end
  end
"#;

const EXERCISE: &str = r##"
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
  function check(i, value) probe(i) return value end
  log = ""
  Alternatives(0, nil, false)
  Alternatives(false, 0, false)
  Alternatives(false, nil, 0)
  assert(log == "1121234", log)
  log = ""
  assert(select("#", Accept(false, 1, nil, 2)) == 3)
  assert(select("#", Accept(1, false)) == 1)
  assert(select("#", Accept(1, 0, nil, 2)) == 2)
  assert(log == "11212", log)
  log = ""
  assert(select("#", Fallback(0, false)) == 2)
  assert(select("#", Fallback(false, 1)) == 0)
  assert(log == "11234", log)
  function keep(f) get = f end
  local outer, saved = Scope(false)
  assert(outer == 9 and saved == 4 and Scope(true) == false)
  local function truth(t)
    local less, different, strict, fallback, selected, present = Truth(0, 1, t)
    assert(less and different and strict == (t == true))
    assert(fallback == (t or false) and selected == (t and true) and present == not not t)
  end
  truth(nil)
  truth(false)
  truth(0)
  truth("")
  truth(true)
  log = ""
  Disabled(nil)
  Ignore(false, a)
  Ignore(true, a)
  assert(not pcall(Ignore, false, nil))
  mt.__lt = function() probe(1) return false end
  mt.__le = function() error("wrong comparison") end
  Order(a, b)
  Order(0/0, 1)
  assert(log == "655867586199", log)
  log = ""
  assert(select("#", Dispatch(0, false)) == 1)
  assert(select("#", Dispatch(false, 0, nil)) == 2)
  assert(select("#", Dispatch(false, nil, 1, nil)) == 2)
  assert(log == "112123", log)
  log = ""
  function observe(f, value)
    assert(f() == nil)
    keep(f)
    return value
  end
  assert(Late(4, probe)() == 4)
  assert(Early(5) == 5 and get() == 5)
  local first, second = Both(false, 0)()
  assert(first == false and second == 0 and log == "1423", log)
  log = ""
  Mutual(0, 1)
  Mutual(false, 0)
  Separate(0, 1)
  assert(log == "131231323", log)
  assert(Present(nil, 3) == false and Present(false, nil) == nil)
  assert(Present(0, 4) == 4 and Strict(0, false) == true and Strict(nil, 0) == 0)
  assert(Scalar(0, 2) == false and Scalar(false, 3, 4) == 3)
  assert(select("#", Scalar(false)) == 1 and select("#", Scalar(false, nil, 2)) == 1)
  assert(Passthrough(nil) == nil and Passthrough(false) == false and Passthrough(0) == 0)
  assert(1 / NumberKind(-1 / math.huge) == math.huge)
  if math.type then assert(math.type(NumberKind(0.0)) == "integer") end
  local reads = 0
  local t = setmetatable({}, {__index = function() reads = reads + 1 return reads end})
  assert(Reread(t) == 2)
  log = ""
  Either(false)
  Either(0)
  assert(log == "4545", log)
  Nested(4)
  assert(Read() == 4)
  local function none() end
  assert(select("#", Select(true, true, produce)) == 2)
  assert(select("#", Select(false, true, produce, nil, 8)) == 1)
  assert(select("#", Select(false, false, produce)) == 1)
  assert(select("#", Select(false, false, none)) == 1)
  assert(select("#", Conditional(false, produce)) == 1)
  assert(select("#", Conditional(true, none)) == 1)
  assert(Conditional(false, error) == nil)
  log = ""
  assert(Initialized(false, probe) == 1 and Initialized(true, probe) == 2)
  assert(Captured(false, probe) == 7 and get() == 7)
  assert(Captured(true, function() return false, 3 end) == false and get() == false)
  assert(FallbackValue(false, nil) == nil and FallbackValue(0, false) == 0)
  assert(log == "112", log)
  assert(select("#", Finished(none)) == 1 and Finished(produce) == nil)
  assert(Finished(function() return false, true end) == false)
  assert(Stop(true, 1) == 1 and Stop(false, 1) == false and Stop(false, false) == nil)
  assert(Continue(true, true) == 1 and Continue(false, true) == 2)
  assert(Continue(1, false) == 3 and log == "1123")
  assert(FalseOrNil(0) == false and FalseOrNil(false) == nil)
  local function next(i)
    probe(3)
    assert(i < 3)
    if i < 2 then return i end
  end
  log = ""
  assert(Header(1, next, probe) == 1 and Header(4, next, probe) == 2)
  assert(log == "3030313", log)
  log = ""
  assert(Counter(next, probe) == 2 and log == "3003113", log)
  log = ""
  assert(Inside(next, probe) == 2 and log == "30313", log)
  Inactive(false)
  Inactive(0)
  assert(log == "3031322", log)
  local api = Registry.factory
  assert(api:get()() == api and Registry.static(0, 1) == 1)
  assert(select("#", Send(api, 9, nil, 3)) == 4)
  local receiver, key, empty, last = Send(api, 9, nil, 3)
  assert(receiver == api and key == 9 and empty == nil and last == 3)
  local second = {}
  assert(Swap({}, second, api.call, 4) == second)
  return log
"##;

pub(super) fn function<'a>(source: &'a str, name: &str) -> &'a str {
  let part = source
    .strip_prefix("function ")
    .unwrap_or(source)
    .split("\nfunction ")
    .find(|part| part.strip_prefix(name).is_some_and(|s| s.starts_with('(')))
    .unwrap_or_else(|| panic!("missing function {name}\n{source}"));
  // Stock interpreter fixtures append their exercise to the last function.
  // Nested functions are indented. Stop at this definition's own end.
  let header = part.lines().next().unwrap();
  if header.ends_with(" end") {
    return header;
  }
  part.find("\nend\n").map_or(part, |end| &part[..end + 4])
}

fn inspect(source: &str, stripped: bool) {
  let function = |name: &str| function(source, name);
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
  for (name, operator) in [
    ("Alternatives", " and "),
    ("Accept", " or "),
    ("Dispatch", " or "),
  ] {
    let body = function(name);
    assert_eq!(body.matches("if ").count(), 1, "{body}");
    assert!(body.contains(operator) && !body.contains("else"), "{body}");
  }
  assert!(!function("Fallback").contains("else"), "{source}");
  let mutual = function("Mutual");
  assert!(
    mutual.contains(" or ") && mutual.matches("probe(3)").count() == 1,
    "{mutual}"
  );
  assert_eq!(
    function("Separate").matches("probe(3)").count(),
    2,
    "{source}"
  );
  for name in ["Present", "Scalar"] {
    let body = function(name);
    assert!(body.contains(" and ") && !body.contains("if "), "{body}");
  }
  assert!(function("Strict").contains("return true"), "{source}");
  assert!(!function("Passthrough").contains("if "), "{source}");
  let either = function("Either");
  assert!(
    !either.contains("if ") && either.matches("probe(5)").count() == 1,
    "{either}"
  );
  assert!(
    !source.contains("then\n\n") && !source.contains(")\n\n  local function"),
    "{source}"
  );
  for name in ["Select", "Conditional"] {
    let body = function(name);
    assert!(
      !body.contains("local ") && body.contains("return ("),
      "{body}"
    );
  }
  assert!(function("FallbackValue").contains(" or "), "{source}");
  let finished = function("Finished");
  assert!(
    !finished.contains("if ") && !finished.contains("local "),
    "{finished}"
  );
  assert!(!source.contains("unreachable()"), "{source}");
  let distinct = function("FalseOrNil");
  assert!(
    distinct.contains("return false") && distinct.contains("return nil"),
    "{distinct}"
  );
  for name in ["Header", "Counter"] {
    let body = function(name);
    assert!(
      body.contains("while ") && !body.contains("if ") && !body.contains("break"),
      "{body}"
    );
  }
  assert!(function("Header").contains(" and "), "{source}");
  assert!(
    function("Inside").contains("while true do\n    local "),
    "{source}"
  );
  assert!(!function("Inactive").contains("while "), "{source}");
  assert!(function("Send").contains(":call(...)"), "{source}");
  if stripped {
    assert!(
      source.contains("function Registry.factory.call("),
      "{source}"
    );
  } else {
    assert!(
      source.contains("function Registry.factory:call(key, ...)"),
      "{source}"
    );
    assert!(
      source.contains("function Registry.factory:get()"),
      "{source}"
    );
    assert!(
      source.contains("function Registry.static(other, self)"),
      "{source}"
    );
  }
  assert!(function("Scope").contains("else"), "{source}");
  let truth = function("Truth");
  assert_eq!(truth.matches("== true").count(), 1, "{truth}");
  assert!(
    !truth.contains("== false") && truth.matches("and true or false").count() == 1,
    "{truth}"
  );
  let disabled = function("Disabled");
  assert!(
    !disabled.contains("local ") && !disabled.contains("if ") && !disabled.contains("notify("),
    "{disabled}"
  );
  let ignore = function("Ignore");
  assert!(
    !ignore.contains("unreachable") && !ignore.contains("or false"),
    "{ignore}"
  );
  assert_eq!(ignore.matches("probe(6)").count(), 1, "{ignore}");
  assert!(function("Order").contains("not ("), "{source}");
  for name in ["Late", "Both"] {
    let body = function(name);
    assert!(
      body
        .lines()
        .any(|line| line.trim_start().starts_with("local ") && line.contains(" = ")),
      "{body}"
    );
  }
  let early = function("Early");
  assert!(
    early
      .lines()
      .any(|line| line.trim_start().starts_with("local ") && !line.contains('=')),
    "{early}"
  );
}
