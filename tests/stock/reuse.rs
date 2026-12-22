//! The same operand lifetimes occur on every supported Lua dialect.

// A weak key or value survives only while a strong reference remains.
// Each script forces a full collection and checks both sides of the update.
pub const WEAK_REFERENCES: &[&str] = &[
  include_str!("reuse/argument_copy.lua"),
  include_str!("reuse/unread_call.lua"),
  // The environment escapes to a helper. No bytecode lookup mentions
  // the exported function's full name.
  r#"
  collectgarbage("stop")
  local held = setmetatable({}, {__mode = "v"})
  function PublicSend(make)
    local saved = make()
  end
  local function observe(send, make, row)
    send(make)
    return row.x, 1, 2
  end
  local send = rawget(_G, "Public" .. "Send")
  observe(send, function()
    local item = {}
    held[1] = item
    return item
  end, setmetatable({}, {__index = function()
    collectgarbage()
    print(held[1] ~= nil)
  end}))
  "#,
  include_str!("reuse/conditional_operands.lua"),
  include_str!("reuse/grouped_stores.lua"),
  include_str!("reuse/lookup_results.lua"),
  include_str!("reuse/captured_operands.lua"),
  include_str!("reuse/compared_booleans.lua"),
  include_str!("reuse/shared_operands.lua"),
  include_str!("reuse/field_operands.lua"),
  include_str!("reuse/computed_fields.lua"),
  include_str!("reuse/parallel_stores.lua"),
  include_str!("reuse/guard_temporaries.lua"),
  include_str!("reuse/copy_slots.lua"),
  include_str!("reuse/iteration_flags.lua"),
  include_str!("reuse/loop_results.lua"),
  include_str!("reuse/list_entries.lua"),
  include_str!("reuse/guard_returns.lua"),
  include_str!("reuse/call_observers.lua"),
  include_str!("reuse/local_updates.lua"),
  include_str!("reuse/assignment_frames.lua"),
  include_str!("reuse/skipped_operands.lua"),
  include_str!("reuse/field_callbacks.lua"),
  include_str!("reuse/choice_scopes.lua"),
  // A shorter group replaces the results of a call or a sequence of
  // copies. A later call can observe which locals the branch released.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function read()
  collectgarbage()
  print(held[1] ~= nil, held[2] ~= nil, held[3] ~= nil)
  local a, b, c = {}, {}, {}
  held[1], held[2], held[3] = a, b, c
  return a, b, c
end
local function visit(first, again, read)
  do
    local ok, message, code = read()
    if not ok then return nil, message, code end
  end
  local value
  if first then
    local message, code
    value, message, code = read()
    if not value then return nil, message, code end
  end
  if again then
    local next_value = read()
    return next_value
  end
  return value
end
local function copy(first, again, read)
  do
    local ok, message, code = first, again, read
    if not ok then return nil, message, code end
  end
  local value = false
  if first then
    local message, code
    value, message, code = read()
    if not value then return nil, message, code end
  end
  if again then
    local next_value = read()
    return next_value
  end
  return value
end
local function retry(first, again, read)
  do
    local ok, message = read()
    if not ok then return nil, message end
  end
  local value
  if first then
    local message, code
    value, message, code = read()
    if not value then return nil, message, code end
  end
  repeat
    local message, code
    value, message, code = read()
    if not value then return nil, message, code end
  until value
  return value
end
for _, visit_block in ipairs({ visit, copy, retry }) do
  print(visit_block(true, true, read) ~= nil)
end"#,
  // A later call can set the stack height for an earlier lookup.
  // A branch-local nil can release a temporary only on that branch.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function spill()
  local x, y, z = {}, {}, {}
  held[1], held[2], held[3] = x, y, z
end
local function later(spill, src, run, get)
  spill()
  local first = src.first
  if run then
    local item
    item = get()
    return item
  end
  return src.last
end
local function branch(spill, src, run, get)
  spill()
  if src.first then local prior = src.previous end
  if run then
    local left, right
    left, right = get()
    return left, right
  end
  return src.last
end
local src = setmetatable({}, { __index = function(_, key)
  collectgarbage()
  print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil)
  return true
end })
local function get() return "left", "right" end
for _, run in ipairs({ true, false }) do
  print(later(spill, src, run, get))
  print(branch(spill, src, run, get))
end"#,
  // A local below the test determines which slots both arms write.
  // Even dead updates can reserve space for the next lookup.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function spill()
  local x, y = {}, {}
  held[1], held[2] = x, y
end
local function entry(spill, src, flag, ...)
  local v
  spill()
  if flag then v = nil else v = false end
  return src.mark
end
local function replace(spill, src, flag)
  spill()
  local v = src.x
  if v then v = src.z
  elseif flag then v = src.x
  else v = src.z end
  return src.last, v
end
local function choose(spill, src, flag)
  spill()
  local v = src.x
  if flag then v = 2 else v = 3 end
  return src.last, v
end
local function boolean(spill, src, flag)
  spill()
  local v = src.x
  if flag then v = true else v = false end
  local x = src.mark
  return v, x
end
local function convert(spill, src, flag)
  spill()
  local v = src.x
  if flag then v = not not flag else v = false end
  if src.mark then return v end
end
local function dead(spill, src, flag)
  spill()
  local v
  if v or flag then v = true else v = false end
  return src.mark
end
local function nil_guard(spill, src, flag)
  spill()
  local v
  if not v then v = not not flag else v = false end
  return src.mark
end
-- The first lookup writes directly to v. A separate declaration
-- would put it one slot higher, above spill's first temporary.
local function initialized(spill, src, flag)
  spill()
  local v = src.x
  if v then
    if flag then v = src.z else v = 1 end
  else
    v = src.z
  end
  src.done = v
  return v
end
-- A final return with no values does not reuse a test slot when
-- both paths already returned. A nil test can become just a jump.
local function tested(spill, src, flag)
  spill()
  local seen = src.x
  if not not seen then return seen else return flag end
end
local function single(spill, src)
  for i = 1, 1 do
    spill()
    local seen = src.x
    local missing
    if missing then return seen end
  end
end
local function compare(make, src, flag, box)
  box.a = make()
  if (flag and false) == true then
    src.x = 1
    return src.y
  else
    src.x = 2
    return src.y
  end
end
-- Bypassing a lookup in a test does not store the false flag.
local function bypass(spill, src, flag)
  spill()
  local v = src.x
  if flag and src.x then
    if false then v = 2 else v = 1 end
  else
    v = 1
  end
  return src.last, v
end
-- Either skipped call reserves the same argument slot.
local function skipped(spill, src, report)
  spill()
  local v = src.x
  if true then
    if false then report(v) else src.z = v end
  else
    report(v)
  end
  src.done = v
end
for _, state in ipairs({ true, false }) do
  local function observe(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil)
    return state
  end
  local src = setmetatable({}, { __index = observe, __newindex = observe })
  print(entry(spill, src, state))
  replace(spill, src, true)
  choose(spill, src, state)
  print(boolean(spill, src, state))
  print(convert(spill, src, state))
  print(dead(spill, src, state))
  print(nil_guard(spill, src, state))
  print(tested(spill, src, state))
  print(single(spill, src))
  local function make()
    local value = {}
    held[1] = value
    return value
  end
  print(compare(make, src, state, setmetatable({}, { __mode = "v" })))
  print(initialized(spill, src, state))
  print(bypass(spill, src, state))
  skipped(spill, src, print)
end"#,
  // An elseif can clear the previous test's temporary. A skipped
  // call or double negation can set the height of the whole frame.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function spill()
  local x, y = {}, {}
  held[1], held[2] = x, y
end
local function lower(spill, src, flag)
  spill()
  local v = src.x
  if false then src.z = v
  elseif flag then src.z = 1
  else src.z = v end
  src.done = v
  return v
end
local function reuse(spill, src)
  spill()
  local v = src.x
  if nil then src.z = v
  elseif false then src.z = 1
  else src.z = v end
  return src.last
end
local function skipped(spill, src)
  spill()
  local v = src.x
  if false then src.z = v
  elseif v then src.z = 1
  else src.z = v end
  return src.last, v
end
local function nested(spill, src, flag)
  spill()
  local v = src.x
  if flag then src.z = 1
  elseif false then src.z = v
  elseif v then src.z = 2
  else src.z = v end
  return src.last, v
end
local function store(spill, src)
  spill()
  local v = src.x
  if nil then src.z = v
  elseif not not src.x then src.z = 1
  else src.z = v end
  return src.last
end
local function repeated(spill, src, flag, send)
  spill()
  local v = src.x
  if flag then src.z = v
  elseif flag then send(v)
  else src.z = v end
  return src.last
end
local function bypassed(spill, src, flag, send)
  local v = flag
  spill()
  if flag then src.z = v
  elseif nil then send(v)
  else src.z = v end
  if src.last then return v end
end
local function threaded(spill, src, send)
  spill()
  local v = src.x
  if v and false then src.z = v
  elseif false then send(v)
  else src.z = v end
  return src.last
end
local function unused_not(spill, src, flag)
  spill()
  local v = src.x
  if true then src.z = v
  elseif not not flag then v = 1
  else v = 2 end
  src.done = v
  return v
end
for _, state in ipairs({ true, false }) do
  local function observe(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil)
    return state
  end
  local src = setmetatable({}, { __index = observe, __newindex = observe })
  print(lower(spill, src, state))
  print(reuse(spill, src))
  skipped(spill, src)
  nested(spill, src, false)
  store(spill, src)
  print(repeated(spill, src, state, error))
  print(bypassed(spill, src, state, error))
  print(threaded(spill, src, error))
  print(unused_not(spill, src, state))
end"#,
  // Even a return after two unconditional exits can reserve the last
  // slot in the frame where a lookup observes the preceding call.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function spill()
  local t = {}
  held[1] = t
end
local function choose(spill, src, ready)
  local value = ready
  spill()
  if value then
    return src.first
  else
    return src.second
  end
  return src.last, value
end
local function filter(spill, src, kind, report)
  local value = kind
  spill()
  if value ~= 37 then
    return src.first
  elseif value == 3 then
    report(src.other)
  else
    return src.first
  end
  return src.last, value
end
local src = setmetatable({}, { __index = function(_, key)
  collectgarbage()
  print(key, held[1] ~= nil)
end })
choose(spill, src, true)
choose(spill, src, false)
filter(spill, src, 37, error)"#,
  // The previous value stays in its slot until the assignment has
  // finished evaluating both the comparison and the computed key.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d = hold(1), hold(2), hold(3), hold(4)
end
local function compare(spill, src, yes, report, other, ...)
  spill()
  local value
  value = src.x == 1
  return value
end
local function early(spill, src, yes, report, other, ...)
  spill()
  local value = src.y
  value = src[src.x and other(src.z)]
  return value
end
local function staged(spill, src, yes, report, other, ...)
  spill()
  local value = src.y
  value = src[other()]
  if not value then value = 1 end
  return src.z, value
end
local function other() return 1, 2 end
for _, value in ipairs({ true, false }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil, held[5] ~= nil)
    if key == "x" then return value end
    if key == "y" then return hold(5) end
    if key == "z" then return true end
  end })
  for _, run in ipairs({ compare, early, staged }) do
    print(run(spill, src, value, error, other, value))
    print(run(spill, src, not value, error, other))
  end
end"#,
  // A local below a constructor fixes the frame used by lookups in
  // its fields and by the first callback after the constructor.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function nested(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  local t = { flag = { value = seen and src.x } }
  return src.z, t.flag.value
end
local function staged(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  local t = {}
  t.x = seen and src.x
  t.y = src.y
  return src.z, t.x, t.y
end
local function list(spill, src, yes, report, other, ...)
  spill()
  local seen = 1
  local t = { {seen}, src.y }
  return src.z, t[1][1], t[2]
end
local function other() return 1, 2 end
for _, value in ipairs({ true, false }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
    if key == "x" then return value end
    if key == "z" then return true end
  end })
  for _, run in ipairs({ nested, staged, list }) do
    print(run(spill, src, value, error, other, value))
    print(run(spill, src, not value, error, other))
  end
end"#,
  // An unused slot can set the base of the first call without
  // extending the live result's scope into the next branch.
  r#"collectgarbage("stop")
local weak = setmetatable({}, {__mode = "v"})
local function watch(v) weak[1] = v end
local function make() return {} end
local log = ""
local function read()
  collectgarbage()
  log = log .. (weak[1] == nil and "-" or "+")
  return log
end
local proxy = setmetatable({}, {__index = read})
local function run(make, watch, flag, read, proxy)
  do
    local padding, value = 1, make()
    watch(value)
  end
  if flag then read() end
  return proxy.x
end
return run(make, watch, true, read, proxy), run(make, watch, false, read, proxy)
"#,
  // A local below a call can keep its slot through a later update.
  // The first lookup observes the call's frame. The next lookup also
  // observes whether the copy and the tested local had separate slots.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function guarded(spill, src, yes, report, other, ...)
  local value
  if yes then spill() end
  value = src.x
  return src.z, value
end
local function pair(spill, src, yes, report, other, ...)
  local x, y
  if yes then spill(yes) end
  x = src.x
  y = src.y
  return src.z, x, y
end
local function direct(spill, src, yes, report, other, ...)
  local value
  spill()
  value = src.x
  return src.z, value
end
local function assigned(spill, src, yes, report, other, ...)
  local value
  local unused = spill()
  value = src.x
  return src.z, value
end
local function overwritten(spill, src, yes)
  local value = 0
  spill()
  value = src.x
  return src.z, value
end
local function copied(spill, src, yes)
  local value = src.y
  spill()
  local nextValue = src.x
  value = nextValue
  return src.z, value
end
local function tested(spill, src, yes)
  local value = 0
  spill()
  local copy = src.x
  value = copy
  if value then value = 1 end
  return src.z, value
end
local function fallback(spill, src, yes)
  local value = 0
  spill()
  local copy = src.x or yes
  value = copy
  return src.z, value
end
local function branch(spill, src, yes)
  local value = 0
  spill()
  local copy = yes
  value = copy
  if value then value = src.y else value = src.x end
  return src.z, value
end
local function other() return 1, 2 end
for _, value in ipairs({ true, false }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
    if key == "x" then return value end
    if key == "z" then return true end
  end })
  for _, run in ipairs({ guarded, pair, direct, assigned, overwritten, copied, tested, fallback, branch }) do
    print(run(spill, src, value, error, other, value))
    print(run(spill, src, not value, error, other))
  end
end"#,
  // A guard can reuse the result of a call on just one path. Its
  // temporary must replace that result before the final lookup.
  r#"collectgarbage("stop")
local function check(mk, probe, yes)
  do local first = mk() end
  if yes and false then end
  return probe.x
end
local function alternative(mk, probe, yes)
  do local first = mk() end
  if yes or false then end
  return probe.x
end
local function compare(mk, probe, other)
  do local first = mk() end
  if other < probe and false then end
  return probe.x
end
local held = setmetatable({}, { __mode = "v" })
local function create()
  local value = {}
  held[1] = value
  return value
end
local function observed()
  collectgarbage()
  print(held[1] ~= nil)
  return true
end
local mt = { __index = observed, __lt = observed }
local probe = setmetatable({}, mt)
for _, value in ipairs({ true, false }) do
  print(check(create, probe, value), alternative(create, probe, value))
end
print(compare(create, probe, setmetatable({}, mt)))"#,
  // An extra nil can overwrite a reference without declaring another
  // local. Neither a temporary nor a later declaration can take its place.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function compared(spill, src, yes, report, other, ...)
  spill()
  local value = nil, nil
  if src.x == src.y then value = "equal" else value = "different" end
  return src.z, value
end
local function scalar(spill, src, yes, report, other, ...)
  spill()
  local value = nil, nil
  value = true
  return src.z, value
end
local function direct(spill, src, yes, report, other, ...)
  spill()
  local value = nil, nil
  while value do value = nil end
  return src.z, value
end
local function staged(spill, src, yes, report, other, ...)
  spill()
  local value
  value = not ...
  return src.z, value
end
local function upper(spill, src, yes, report, other, ...)
  spill()
  local value = nil, nil, nil
  local condition = src.x
  if condition then value = 0 else value = 1 end
  local function saved() return value end
  return src.z, saved()
end
local function real(spill, src, yes, report, other, ...)
  spill()
  local value, extra
  if src.x then value = yes else value = 0 end
  return src.z, value, extra
end
local function other() return 1, 2 end
for _, value in ipairs({ true, false }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
    if key == "x" then return value end
    if key == "z" then return true end
  end })
  for _, run in ipairs({ compared, scalar, direct, staged, upper, real }) do
    print(run(spill, src, value, error, other, value))
    print(run(spill, src, not value, error, other))
  end
end"#,
  // An unused initializer below a condition determines the slots used
  // by both operands. Moving the test down can keep an object alive.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function testedField(spill, src, yes, report, other, ...)
  local seen = src.x or {}
  if not seen then report(yes) end
  spill()
  local value
  if src.x then value = 0 else value = 1 end
  return src.z, value
end
local function testedArg(spill, src, yes, report, other, ...)
  local seen = yes
  local f = function() return seen end
  spill()
  local value
  if ... then value = false else value = true end
  return src.z, value
end
local function comparedField(spill, src, yes, report, other, ...)
  local seen = src.x or {}
  if not seen then report(yes) end
  spill()
  local value
  if src.x == src.y then value = "same" else value = "different" end
  return src.z, value
end
local function initialized(spill, src, yes, report, other, ...)
  local seen = src.x or {}
  if not seen then report(yes) end
  spill()
  local value = false
  if yes or src.x then value = 0 else value = 1 end
  return src.z, value
end
local function discardedTable(spill, src, yes, report, other, ...)
  local seen = yes
  local f = function() return seen end
  spill()
  local value = {}
  if src.x then value = 0 else value = 1 end
  return src.z, value
end
local function other() return 1, 2 end
for _, value in ipairs({ true, false }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
    if key == "x" then return value end
    if key == "z" then return true end
  end })
  for _, run in ipairs({ testedField, testedArg, comparedField, initialized, discardedTable }) do
    print(run(spill, src, value, error, other, value))
    print(run(spill, src, not value, error, other))
  end
end"#,
  // An unexecuted operand can still reserve space before the first
  // lookup. A second test can reuse the original slot, and a jump can
  // reach RETURN directly or a load that supplies the returned value.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function paired(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if src.y ~= nil or true or false then return seen else return false and report(yes, src.y, seen) end
end
local function skipped(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true or true or not report(yes) then return seen else return true or report(yes) end
end
local function more(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (true or ...) and ... then return yes, src.y else return false and other() end
end
local function returnLocal(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if (yes and true) and (seen or false) then return src.z else return other(yes) end
end
local function empty(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true then return else return nil and (false and seen) end
end
local function off(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if false and src.y then return yes, src.y else return true or ... end
end
local function forced(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (seen and false) and seen then return else return src.z end
end
local function flag(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (seen or not yes) or true or true then return not not seen else return nil and src.z end
end
local function never(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (seen or not seen) or true or true then return yes else return true or ... end
end
local function negate(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if not not seen or true or true then return src.z else return nil and src.z end
end
local function compare(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if (src.x == seen or true) and src.y then return yes, src.y else return true or yes end
end
local function overwrite(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if 77 or report(yes) then return src.x and yes else return true or report(yes, src.y, seen) end
end
local function reuse(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (77 or true) or true then return yes else return false and seen end
end
local function joined(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if (src.x == seen or true) and not yes then return yes, src.y else return false and src.z end
end
local function nested(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if (src.x == seen or true) or (src.x == seen or false) then return seen else return 0 or report(yes, src.y, seen) end
end
local function other() return 1, 2 end
for _, value in ipairs({ true, false }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
    if key == "x" then return value end
    if key == "z" then return true end
  end })
  for _, run in ipairs({
    paired, skipped, more, returnLocal, empty, off, forced,
    flag, never, negate, compare, overwrite, reuse, joined, nested,
  }) do
    print(run(spill, src, value, error, other, value))
    print(run(spill, src, not value, error, other))
  end
end"#,
  // A final copy can reserve the highest slot observed by a lookup.
  // The method call reserves it independently.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function publish(spill, src)
  spill()
  local output = src.value
  local copy = output
  return copy
end
local function open(spill, src)
  spill()
  local output = src:make("value")
  local copy = output
  return copy
end
local function read()
  collectgarbage()
  print(held[1] ~= nil, held[2] ~= nil, held[3] ~= nil)
  return 42
end
local src = setmetatable({ make = read }, { __index = read })
print(publish(spill, src), open(spill, src))"#,
  // A double negation writes a boolean before a later lookup. The
  // last return can reserve space even when opposite guards cover it.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function negated(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if not not seen then return src.z else return true or ... end
end
local function ordered(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if not seen and seen then return yes, src.y else return true or (src.z and other()) end
end
local function nested(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if (not not seen and true) or src.y then return yes else return true or yes end
end
local function other() return 1, 2 end
for _, value in ipairs({ true, false }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
    if key == "x" then return value end
    if key == "z" then return true end
  end })
  for _, run in ipairs({ negated, ordered, nested }) do
    print(run(spill, src, value, error, other, value))
    print(run(spill, src, not value, error, other))
  end
end"#,
  // A known branch can still conditionally release a reference.
  // A skipped argument list can set the size of the caller's frame.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local t = {}
  held[n] = t
  return t
end
local function spill()
  local a, b, c, d, e = hold(1), hold(2), hold(3), hold(4), hold(5)
end
local function late(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if not src.x or src.y ~= nil or yes or not yes or false then
    return (other())
  else
    return nil and report(yes)
  end
end
local function reuse(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (... or nil) and true or true then return (other()) else return true or seen end
end
local function clear(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if seen or true or true then return src.z else return nil and (true or yes) end
end
local function replaced(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (not seen or ... or true) and (not src.y and not not src.z and yes) then
    return
  else
    return true or report(yes, src.y, seen)
  end
end
local function other() return 1, 2 end
for _, value in ipairs({ true, false }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
    if key == "x" then return value end
    if key == "z" then return true end
  end })
  for _, run in ipairs({ late, reuse, clear, replaced }) do
    print(run(spill, src, value, error, other, value))
    print(run(spill, src, not value, error, other))
  end
end"#,
  // A skipped return can use a local or set the size of the whole frame.
  // Force collection in the comparison operands before the chosen return.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function keep(n, value)
  held[n] = value
  return value
end
local function spill()
  local a, b, c, d = keep(1, {}), keep(2, {}), keep(3, {}), keep(4, {})
end
local function compare(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if (src.x == seen and true) or true then
    return src.x and yes
  else
    return true or report(yes, src.y, seen)
  end
end
local function direct(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true then return seen else return report(yes) end
end
local function open_tail(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true then return seen else return ... end
end
local function identity(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (yes or false) and true then return else return yes end
end
local function skipped(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (src.x == seen and true) or false then return else return true or report(yes, src.y, seen) end
end
for _, answer in ipairs({ true, false }) do
  local meta = {
    __eq = function()
      print("compare", answer)
      return answer
    end
  }
  local subject = setmetatable({}, meta)
  local lookups = 0
  local source = setmetatable({}, {
    __index = function(_, key)
      lookups = lookups + 1
      collectgarbage()
      print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil, held[5] ~= nil)
      if lookups == 1 then return keep(5, setmetatable({}, meta)) end
      return true
    end,
  })
  assert(compare(spill, source, subject, error) == subject)
  assert(direct(spill, source, subject, error) == true)
  assert(lookups == 3)
  assert(open_tail(spill, source, subject, error) == true)
  assert(select('#', identity(spill, source, subject, error)) == 0)
  assert(identity(spill, source, false, error) == false)
  assert(select('#', skipped(spill, source, subject, error)) == 0)
  assert(lookups == 8)
end"#,
  // The self-assignment is the closure's only reference to retained.
  // Removing it drops the capture before the callback can run.
  r#"collectgarbage("stop")
local observed = setmetatable({}, { __mode = "v" })
local function check()
  collectgarbage()
  print(observed[1] ~= nil)
end
local function keep()
  local retained = {}
  observed[1] = retained
  return function()
    retained = retained
    check()
  end
end
local read = keep()
collectgarbage()
read()
read = nil
check()"#,
  // A captured table can reuse a call's slot or be copied into a
  // binding that already owns it. Watch both sides of the next lookup.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local count = 0
local function make()
  count = count + 1
  local value = {}
  held[count] = value
  return value
end
local function touch(t) assert(t == held[2]) end
local src = setmetatable({}, {
  __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil)
    return true
  end,
})
local function build(src, make, touch, active)
  if active then
    local t = make()
    do
      local inner = make()
      touch(inner)
    end
    t = {}
    t.present = src.value == nil
    t.active = src.active
    return t, function() return t end
  else
    return src.value
  end
end
local t, read = build(src, make, touch, true)
assert(read() == t and not t.present and t.active)
count = 0
local function fresh(src, make, touch, active)
  if active then
    do
      local old = make()
      local inner = make()
      touch(inner)
    end
    local t = {}
    t.present = src.value == nil
    t.active = src.active
    return t, function() return t end
  else
    return src.value
  end
end
local t, read = fresh(src, make, touch, true)
assert(read() == t and not t.present and t.active)
local function pair(src, make, touch, save)
  for i = 1, 2 do
    local old = make()
    save(function() return old end)
    do
      local x = make()
      touch(x)
      local y = make()
      touch(y)
    end
    local t = {}
    t.present = src.value == nil
    t.active = src.active
    return t, function() return t end
  end
end
count = 0
local saved
local function save(f) saved = f end
local function use(x) assert(x == held[count]) end
local t, read = pair(src, make, use, save)
assert(read() == t and saved() == held[1] and not t.present and t.active)
local function published(src, make, store)
  for i = 1, 2 do
    local item = make()
    store[1] = item
    local t = {}
    t.present = src.value == nil
    t.active = src.active
    return t, function() return t end
  end
end
count = 0
local t, read = published(src, make, setmetatable({}, { __mode = "v" }))
assert(read() == t and not t.present and t.active)"#,
  // An unconditional jump can bypass a literal or load it. Even the
  // skipped call's frame is visible to an earlier __index callback.
  r#"collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(i)
  local t = {}
  held[i] = t
  return t
end
local function spill()
  local a, b, c, d = hold(1), hold(2), hold(3), hold(4)
end
local function report(x) print("report", x) return x end
local src = setmetatable({}, {
  __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
    return "field"
  end,
})
local function guard(spill, src, yes, report)
  spill()
  local seen = src.x
  if not not src.x or yes then
    report(yes)
    return seen
  else
    return true or report(yes)
  end
end
local function literal(spill, src, yes, report)
  spill()
  local seen = src.x
  if yes or false then return seen else return true or report(yes) end
end
print(guard(spill, src, false, report))
print(literal(spill, src, nil, report))
local function local_choice(x)
  local value = (x or true) and 1 or 2
  return value
end
local function comparison(spill, src, yes)
  spill()
  local seen = yes
  if (src.x == seen and false) or true then return seen else return true or src.z end
end
print(local_choice(false), comparison(spill, src, true))
-- A false result and a nil operand can take the same edge.
local function tested(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if not not yes then return seen else return false and report(yes, src.y, seen) end
end
local function compound(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (not not yes and (true or ...)) then
    return (other())
  else
    return false and report(yes)
  end
end
local function loaded(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if false then return src.z else return true or (src.x or yes) end
end
local function shared(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (nil and nil) or (true or true) then return seen else return true or other() end
end
local function always(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true then return (other()) else return true or report(yes, src.y, seen) end
end
-- Even two equal exits can use temporary space in the test.
local function equal(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if not (...) then return src.z else return src.z end
end
local function guarded(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if not seen and false then return seen else return src.z end
end
local function skipped(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if seen or not seen then return yes else return false and seen end
end
-- The last truth test reuses a discarded temporary. Its write
-- can be seen from a lookup, even if the test is unreachable.
local function redundant(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (77 or true) or true then return src.z else return true or (src.z and other()) end
end
local function slot(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (other() or false) or (not false or true) then return src.x and yes else return yes end
end
local function direct(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if (yes or true) or true then return src.x and yes else return false and (src.z and other()) end
end
local function short(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (not false or true) and (yes or 77) then return other() else return 0 or seen end
end
-- A jump over a condition can point through the first jump in a
-- return expression. Either skipped region can set the stack size.
local function through(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true or src.x == seen then return else return false and report(yes) end
end
local function same_slot(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true or src.x then return seen else return yes end
end
local function open_tail(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true or false then return yes else return ... end
end
local function many(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if false then return yes, src.y else return true or ... end
end
local function before_jump(spill, src, yes, report, other, ...)
  spill()
  local seen = yes
  if true or src.z ~= seen then return else return yes end
end
local function folded(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if true or false then return seen else return yes end
end
local function open_arm(spill, src, yes, report, other, ...)
  spill()
  local seen = src.x
  if (seen or not yes) and false then return ... else return yes end
end
local function other() return 1, 2 end
for _, run in ipairs({
  tested, compound, loaded, shared, always, equal, guarded, skipped,
  redundant, slot, direct, short,
  through, same_slot, open_tail, many, before_jump, folded, open_arm,
}) do
  print(run(spill, src, nil, report, other, "extra"))
  print(run(spill, src, true, report, other, "extra"))
end
-- The discarded result can already be nil or false, or keep an
-- object alive through the following lookup.
local function falsy() return false, hold(4) end
local function absent() return nil, hold(4) end
local function object() return hold(4), false end
print(slot(spill, src, false, report, falsy))
print(slot(spill, src, false, report, absent))
print(slot(spill, src, true, report, object))"#,
  // A compound test, an empty branch and a comparison can all
  // borrow the same temporary. Extending its lifetime changes
  // the strong references visible to the next metamethod.
  r#"collectgarbage("stop")
local box = setmetatable({}, { __mode = "v" })
local trace = ""
local function read()
  collectgarbage()
  trace = trace .. (box.a and "L" or "E")
  return true
end
local probe = setmetatable({}, { __index = read, __newindex = read })
local function make() return {} end
local function first(box, make, probe, yes, read)
  box.a = make()
  if not (not not probe.x and yes == true) then return read() end
  return probe.x
end
local function second(box, make, probe, yes, read)
  box.a = make()
  if not (not not yes or box == probe) then return read() end
  return probe.x
end
local function literal(box, make, probe)
  box.a = make()
  if false then return 1 end
  return probe.x
end
local function compare(box, make, probe, yes)
  box.a = make()
  if (yes and false) == true then probe.x = 1 else probe.x = 2 end
  return probe.y
end
local function branch(box, make, probe, yes)
  box.a = make()
  if not not yes then probe.x = 1 else probe.x = 2 end
  return probe.y
end
first(box, make, probe, true, read)
second(box, make, probe, true, read)
literal(box, make, probe)
compare(box, make, probe, true)
branch(box, make, probe, false)
print(trace)"#,
  // The last local sets the frame size even when a callback runs
  // earlier. A weak value in each spill slot shows which survive.
  r#"collectgarbage("stop")
local weak = setmetatable({}, { __mode = "v" })
local function make(index)
  local value = {}
  weak[index] = value
  return value
end
local function spill()
  local a, b, c, d, e = make(1), make(2), make(3), make(4), make(5)
end
local trace = ""
local function observe()
  collectgarbage()
  for i = 1, 5 do
    trace = trace .. (weak[i] and "+" or "-")
  end
  return true
end
local src = setmetatable({}, { __index = observe, __newindex = observe })
local function choose(spill, src)
  spill()
  local seen = src.x
  if not seen then return seen end
  local m = 1
  return m
end
local function store(spill, src, yes, report)
  spill()
  local seen = true
  src.x = seen
  local m = yes and 1 or 2
  return report(m)
end
local function copy(spill, src, yes)
  if yes then
    spill()
    local seen = src.x or yes
    local m = yes
    return m
  end
  return src.x
end
local function capture(spill, src, yes)
  if yes then
    spill()
    local t = {}
    t.x = src.x
    local seen = t
    local m = function() return seen end
    if m then return seen end
  else
    return src.x
  end
end
local function reuse(spill, src)
  for i = 1, 2 do
    spill()
    local seen = src.x
    do local first = src.y end
    local m = function() return seen end
    if m then return seen end
  end
end
local function negate(spill, src)
  spill()
  local seen = src.x
  if not not seen then return seen end
  return true
end
local function compare(spill, src, yes)
  spill()
  local seen = src.x
  if seen == yes then return seen end
  return seen
end
local function branch(spill, src, yes)
  for i = 1, 1 do
    spill()
    local seen = yes
    if src.y then return true end
    return yes
  end
end
local function bound(spill, src, yes)
  spill()
  local seen = yes
  if seen and yes then return 1 end
  return src.x
end
print(negate(spill, src), compare(spill, src, true))
print(branch(spill, src, true), bound(spill, src, false))
print(choose(spill, src), store(spill, src, true, tostring), copy(spill, src, true))
print(capture(spill, src, true).x, reuse(spill, src), trace)"#,
  // A lookup cleared in one arm can take its slot there. A declaration
  // before the branch would move the spill call up by one register.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function spill(a, b, c)
  local value = {}
  weak[1] = value
end
local src = setmetatable({}, {
  __index = function()
    collectgarbage()
    return weak[1] and "live" or "gone"
  end
})
local function lookup(spill, src, yes, report)
  if yes then
    spill()
    local seen = src.x
    do local first = src.y end
    local m = nil
    return (report(m, seen))
  end
  return src.x
end
print(lookup(spill, src, true, function(_, x) return x end))"#,
  // Keep the call and the clear in one binding before a captured table.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make()
  local old = {}
  weak[1] = old
  return old
end
local src = setmetatable({}, {
  __index = function()
    collectgarbage()
    return weak[1] and "live" or "gone"
  end
})
local function branch(flag, make, src)
  if flag then
    local prev = make()
    prev = nil
    local t = {}
    t.left = src.a
    return function() return t.left end
  else
    return src.a
  end
end
local function loop(make, src)
  for i = 1, 2 do
    local prev = make()
    prev = nil
    local t = {}
    t.left = src.a
    return function() return t.left end
  end
end
print(branch(true, make, src)())
print(loop(make, src)())"#,
  // A later capture can reuse a call's slot. The two field lookups
  // observe when that call and its arguments leave the stack.
  r#"collectgarbage("stop")
local weak = setmetatable({}, { __mode = "v" })
local function make()
  local value = {}
  weak[1] = value
  return value
end
local src = setmetatable({}, {
  __index = function()
    collectgarbage()
    return weak[1] and "live" or "gone"
  end
})
local function build(make, src, consume)
  do
    local old = make()
    consume(old)
  end
  consume(make())
  local t = {}
  t.left = src.a
  t.right = src.b
  return function() return t.left, t.right end
end
local function loop(src, make, consume)
  for i = 1, 2 do
    consume(make())
    local t = {}
    t.left = src.a and src.b
    t.right = src.b
    return function() return t.left, t.right end
  end
end
local function update(make, src)
  for i = 1, 2 do
    local t = make()
    t = {}
    t.left = src.a and src.b
    return function() return t.left end
  end
end
local function arm(run, src, make, consume)
  if run then
    consume(make())
    local t = {}
    t.left = src.a and src.b
    t.right = src.b
    return function() return t.left, t.right end
  end
  return src.a
end
local function echo(...) return ... end
print(build(make, src, echo)())
print(loop(src, make, echo)())
print(update(make, src)())
print(arm(true, src, make, echo)())"#,
  // The first NOT in a double negation writes the result of the test.
  // A wider temporary can keep an earlier argument alive through __index.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function watch(v) weak[1] = v end
local function make()
  local value = {}
  watch(value)
  return value
end
local src = setmetatable({}, {
  __index = function()
    collectgarbage()
    print(weak[1] and "live" or "gone")
    return true
  end
})
local function check(make, src, warm, yes)
  warm(make(), 3, 4)
  local a = src.x
  local b, c = 1, 2
  return not not yes and src ~= nil and not not src.x
end
local function copy(make, src, warm, other)
  warm(make(), 3, 4)
  local s = not not src.x and (src.y or other)
  return src.x, s
end
local function ignore() end
print(check(make, src, ignore, true))
print(copy(make, src, ignore, false))"#,
  // A write can clear the last strong reference before another result
  // is evaluated. A boolean update can reuse a slot cleared by LOADNIL.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make()
  local item = {}
  weak[1] = item
  return item
end
local probe = setmetatable({}, {
  __index = function()
    collectgarbage()
    return weak[1] and "live" or "gone"
  end
})
local function replace(make, probe)
  local item = make()
  item = probe.first
  return item, probe.second
end
local function clear(make, probe)
  local old = make()
  old = nil
  local flag = nil
  flag = not flag
  return { flag, probe.after }
end
local function conditional(make, probe)
  local item = make()
  item = not item
  return item or probe.after
end
print(replace(make, probe))
print(clear(make, probe)[2])
print(conditional(make, probe))"#,
  // Test both a skipped write and a derived return operand. Inlining
  // can bypass the write or clear the result of make() too early.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make()
  local item = {}
  weak[1] = item
  return item
end
local probe = setmetatable({}, {
  __index = function()
    collectgarbage()
    return weak[1] and "live" or "gone"
  end
})
local row = setmetatable({}, { __index = make })
local function decide(weak, row, probe, ready)
  weak[1] = row.fresh
  local next = ready
  next = next and probe.first
  return next, probe.second
end
print(decide(weak, row, probe, true))
print(decide(weak, row, probe, false))
local function result(make, probe)
  local item = make()
  item = not item
  return probe[item]
end
print(result(make, probe))"#,
  // A store into a weak table does not keep the value alive for
  // the next lookup. The original local does.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make() return {} end
local probe = setmetatable({}, {
  __index = function()
    collectgarbage()
    print(weak[1] and "live" or "gone")
  end
})
local function store(weak, make, probe, skip)
  if skip then
    return false
  else
    local item = make()
    weak[1] = item
    local unused = probe.first
  end
  return probe.second
end
store(weak, make, probe, false)"#,
  // A later allocation inside the loop bounds the preceding local's
  // scope. The final lookup sees different lifetimes across Lua versions.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make()
  local item = {}
  weak[1] = item
  return item
end
local function save() end
local function state()
  collectgarbage()
  return weak[1] and "live" or "gone"
end
local probe = setmetatable({}, {
  __index = function(_, key)
    local status = state()
    print(status)
    return status
  end
})
local function run(make, save, probe, skip)
  do
    local old = make()
    save(old)
  end
  repeat
    if skip then
      return
    else
      local item = make()
      save(item)
    end
  until probe.stop
  return probe.done
end
run(make, save, probe, false)"#,
  // The next lookup can see a discarded result in a spare slot.
  // Initializing a local and updating it call factory at distinct bases.
  r#"local weak = setmetatable({}, { __mode = "v" })
local probe = setmetatable({}, {
  __index = function()
    collectgarbage()
    return weak[1] and "live" or "gone"
  end
})
local function factory()
  local item = {}
  weak[1] = item
  return probe, item
end
local function initialize(factory)
  local row = factory()
  return row.key
end
local function update(factory)
  local row
  row = factory()
  return row.key
end
print(initialize(factory), update(factory))"#,
  // A zero-argument call needs no argument slot. Removing the local
  // can shrink the frame or overwrite a discarded result before
  // a comparison, indexed read or method lookup.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function observed()
  collectgarbage()
  return weak[1] ~= nil
end
local probe = setmetatable({}, {
  __lt = observed,
  __index = function(_, key)
    local kept = observed()
    if key == "read" then return function() return kept end end
    return kept
  end
})
local function factory()
  local item = {}
  weak[1] = item
  return probe, item
end
local function compare(read, limit)
  local n = read()
  return n < limit
end
local function select_key(t, key)
  local k = key()
  return t[k]
end
local function invoke(open, ...)
  local reader = open()
  return reader:read(...)
end
print(compare(factory, probe))
print(select_key(probe, factory))
print(invoke(factory))"#,
  // __index can create the callable on demand, including for globals.
  // Its local is the only strong reference during the following call.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function lookup()
  local value = {}
  local function run() return value end
  weak[1] = run
  return run
end
local function observe()
  collectgarbage()
  print(weak[1] ~= nil)
end
local function field(row, observe)
  local f = row.action
  f()
  observe()
end
local function global(observe)
  local f = DynamicAction
  f()
  observe()
end
field(setmetatable({}, { __index = lookup }), observe)
observe()
setmetatable(_G, { __index = lookup })
global(observe)
setmetatable(_G, nil)
observe()"#,
  // A callable table can drop its own receiver inside __call. A real
  // tail call releases the caller's frame, a scalar return keeps it.
  r#"local weak = setmetatable({}, { __mode = "v" })
local row = setmetatable({}, {
  __index = function()
    local item = setmetatable({}, {
      __call = function(self)
        self = nil
        collectgarbage()
        print(weak[1] ~= nil)
        return 1
      end
    })
    weak[1] = item
    return item
  end
})
local function discard(row)
  local f = row.action
  f()
end
local function scalar(row)
  local f = row.action
  return (f())
end
local function tail(row)
  local f = row.action
  return f()
end
discard(row)
scalar(row)
tail(row)"#,
  // A copy in a lower local can keep a call result alive even if
  // __newindex discards it and the next read overwrites that local.
  r#"local weak = setmetatable({}, { __mode = "v" })
local row = setmetatable({}, {
  __newindex = function() end,
  __index = function(_, key)
    if key == "second" then
      collectgarbage()
      return weak[1] and "live" or "gone"
    end
  end
})
local function look(row)
  local item = {}
  weak[1] = item
  return item
end
local function run(row, look)
  do
    local value
    value = look(row)
    row.result = value
  end
  return row.result, row.second
end
local _, answer = run(row, look)
print(answer)"#,
  // Compare the trace with this VM's original. A closure in the
  // return expression can grow the stack on Lua 5.1.
  r#"local weak = setmetatable({}, { __mode = "v" })
local count = 0
local function watch(item)
  count = count + 1
  weak[count] = item
end
local function make()
  local item = {}
  watch(item)
  return item
end
local function read()
  collectgarbage()
  local state = ""
  for i = 1, count do
    state = state .. (weak[i] and "L" or "E")
  end
  return state
end
local factory = setmetatable({ make = make }, { __index = make })
local probe = setmetatable({}, { __index = read })
local function publish(make, box, read)
  local item
  item = make()
  box.value = item
  local result = read()
  return function() return result end
end
local function replace(make, warm, active, read, probe)
  local value = make()
  local copy = warm
  value = copy
  if active then local n = 2 return probe.x end
  return read()
end
local function capture(make, factory, probe)
  local get = make()
  local other = factory.value
  get = factory.value
  do
    local value = probe.x
    get = function() return value end
  end
  return get
end
local function report() end
local function group(make, box, read)
  do
    local item, spare
    item = make()
    box.x = item
  end
  local result = read()
  return function() return result end
end
local function tail(make, box, active, read, probe, warm)
  local spare
  do
    local item
    item = make()
    local copy = warm
    box.x = item
  end
  if active then local n = warm return probe.y end
  return read()
end
local function call(factory, box, active, read, probe, warm)
  do
    local item
    item = factory:make()
    local copy = warm
    box.x = item
  end
  if active then local n = warm return probe.y end
  return read()
end
local function pair(make, box, report, probe)
  do
    local item = make()
    box.x = item
    box.y = item
  end
  report(1)
  return probe.x
end
local function branch(make, box, active, report, probe)
  local item = make()
  box.x = item
  if active then report(1) end
  return probe.y
end
local function old(factory, box, probe)
  local previous = factory.value
  local item, spare
  item = factory.value
  box.x = item
  return probe.x, probe.y
end
print(publish(make, weak, read)())
count = 0
print(replace(make, watch, true, read, probe))
count = 0
print(capture(make, factory, probe)())

count = 0
print(group(make, weak, read)())
count = 0
print(tail(make, weak, true, read, probe, report))
count = 0
print(call(factory, weak, true, read, probe, report))
count = 0
print(pair(make, weak, report, probe))
count = 0
print(branch(make, weak, true, report, probe))
count = 0
print(old(factory, weak, probe))"#,
  // The lookup after the call can observe a reference left in a
  // temporary when the intervening local copy is omitted.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function ignore() end
local target = setmetatable({Default = ignore}, {__index = function(_, key)
  if key == "Value" then return {} end
  collectgarbage()
  print(key, weak[1] == nil)
  return ignore
end})
local function send(target, mode)
  if not target then return end
  target.Default(mode)
  local count = math.floor(target.Value)
  local spare = mode
  if count >= 109 then target.Alert(mode) end
end
local floor = math.floor
math.floor = function(value) weak[1] = value return 110 end
send(target, {})
math.floor = floor
"#,
  // Copies to and from a dead local still affect the frame seen by
  // the next call or metamethod. Check both branches on the same VM.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make()
  local item = {}
  weak[1] = item
  return item
end
local function read()
  collectgarbage()
  print(weak[1] ~= nil)
  return true
end
local function send() end
local probe = setmetatable({}, { __index = read })
local factory = setmetatable({}, { __index = make })
local function overwrite(make, warm, active, probe)
  do local a = make() local b = warm end
  if active then local cleared = warm return probe.y end
  return probe.x
end
local function copy(factory, active, send, probe)
  do local a = factory.value local b = a end
  if active then send(1) else send(2) end
  return probe.x
end
local function store(factory, box, warm, probe)
  do local a = factory.value local b = warm box.a = a end
  if probe.x then end
  return probe.y
end
local function reserve(factory, box, warm, make, probe)
  do local a = factory.value box.a = a local b = warm end
  if make() and false then end
  return probe.x
end
local function release(make, warm, probe, read)
  do local a = make() local b = warm a = warm end
  if probe.x and false then return read(1) else return read(2) end
end
local function reuse(make, warm, active, send, probe)
  do local a = 1 local b = make() local c = warm end
  if not active then local n = 2 send(n) end
  return probe.x
end
for _, active in ipairs({true, false}) do
  overwrite(make, send, active, probe)
  copy(factory, active, send, probe)
  reuse(make, send, active, send, probe)
end
store(factory, weak, send, probe)
reserve(factory, weak, send, make, probe)
release(make, send, probe, read)
"#,
  // A method or field test can leave its result live until the next
  // lookup. A shared return still reuses the original first result slot.
  r#"local box = setmetatable({}, { __mode = "v" })
local function make()
  local value = {}
  box.a = value
  return value
end
local function read()
  collectgarbage()
  print(box.a ~= nil)
  return false
end
local function send() end
local probe = setmetatable({}, {
  __index = function(_, key)
    read()
    if key == "fn" then return send end
  end,
  __newindex = read
})
local factory = setmetatable({make=make}, { __index = make })
local function branch(factory, send, probe)
  if factory:make() then
    send(1)
    return probe.x
  else
    send(2)
    return probe.x
  end
end
local function store(factory, probe)
  if factory.value then probe.x = 1 else probe.x = 2 end
  return probe.y
end
local function result(make, read, yes)
  do local ref = make() end
  if yes then return 1, read() end
  return 2, read()
end
local function direct(make, probe, read)
  do local ref = make() end
  if read() then return 1, probe.x end
  return 2, probe.x
end
local function enter(make, probe, yes)
  if make() then return probe:fn(1)
  elseif yes then return probe:fn(1)
  else return probe:fn(1) end
end
local function action(make, probe, yes, read)
  if make() then probe.x = 1 return read()
  elseif yes then probe.x = 1 return read()
  else probe.x = 1 return read() end
end
local function order(make, probe)
  do local ref = make() end
  if probe.x then return 1, 1, 1 end
  return 1, 1, 2
end
local function compare(factory, probe, active)
  if factory.value == active then return probe.x end
  return probe.x
end
local function test(make, probe, active)
  if not not make() then return probe.x
  elseif active then return probe.x
  else return probe.x end
end
local function skipped(factory, probe, active)
  if factory.value and active or false then return probe.x
  elseif probe.x then return probe.x end
  return probe.x
end
local function observe(active, make, probe)
  if active or make() and false then return probe.x else return probe.y end
end
local function resume(active, make, probe)
  if (make() or false) and active then return probe:fn(1) else return probe:fn(1) end
end
observe(false, make, probe)
resume(true, make, probe)
order(make, probe)
compare(factory, probe, false)
test(make, probe, false)
skipped(factory, probe, false)
branch(factory, send, probe)
store(factory, probe)
result(make, read, false)
result(make, read, true)
direct(make, probe, read)
enter(make, probe, false)
action(make, probe, true, read)
"#,
  // A comparison and a constant store need no result slot. A conditional
  // write or an unused constructor can release a reference. Even a call
  // skipped by both jumps can determine where a metamethod runs.
  r#"local box = setmetatable({}, { __mode = "v" })
local function make()
  local value = {}
  box.a = value
  return value
end
local function read()
  collectgarbage()
  print(box.a ~= nil)
  return true
end
local function send() end
local probe = setmetatable({}, { __index = read, __newindex = read, __lt = read })
local function write(box, make, probe, active)
  do local value = make() box.a = value end
  if active then probe.y = 1 else probe.y = 2 end
  return probe.z
end
local function direct(box, make, probe, other)
  box.a = make()
  if other < probe then probe.x = probe.y else probe.x = probe.y end
  return probe.z
end
local function overwrite(make, probe, active, read)
  do local value = make() end
  if active then
    local pad = {}
    return probe.x
  end
  return read()
end
local function conditional(box, make, probe, active)
  box.a = make()
  if active and false then probe.x = 1 else probe.x = 2 end
  return probe.y
end
local function materialized(box, make, probe, active)
  box.a = make()
  if (active and false) == true then end
  return probe.x
end
local function skipped(box, make, probe, send)
  box.a = make()
  if probe.x and false then send(1) return probe.x end
  return probe.x
end
local function constant(make, send, probe)
  send(1, (make()))
  if false and false then send(3, 4, 5) end
  return probe.x
end
local function fallback(make, send, read, probe)
  send(1, (make()))
  if probe.x and false then send(3, 4, 5) read() else read() end
  return probe.y
end
for _, active in ipairs({ true, false }) do
  write(box, make, probe, active)
  overwrite(make, probe, active, read)
  conditional(box, make, probe, active)
  materialized(box, make, probe, active)
end
direct(box, make, probe, setmetatable({}, getmetatable(probe)))
skipped(box, make, probe, send)
constant(make, send, probe)
fallback(make, send, read, probe)"#,
  // The first call in a branch can reuse the locals that preceded
  // it, including an implicit nil and the result allocated above it.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make()
  local value = {}
  weak[1] = value
  return value
end
local function read()
  collectgarbage()
  print(weak[1] ~= nil)
  return true
end
local function send() end
local probe = setmetatable({}, { __index = read })
local function branch(make, active, read)
  do local n, value = 1, make() end
  if not active then return read() else read() return read() end
end
local function copied(make, active, read, send)
  do local saved, value = send, make() end
  if active then read() return read() else send(2) return read() end
end
local function omitted(make, active, read, send, probe)
  do
    local other
    local value = make()
  end
  if active then
    local x = read()
    return send(x)
  end
  return probe.x
end
local function alternatives(make, active, read, send, probe)
  do local value = make() end
  if not active then return probe.x elseif probe.y then read() else send(1) end
  return read()
end
local function slot(object, watch, active, read)
  do
    local value, padding = object.x, 1
    watch(value)
  end
  if active then read() end
  return read()
end
local function watch(value) weak[1] = value end
slot(setmetatable({}, { __index = make }), watch, true, read)
branch(make, true, read)
copied(make, true, read, send)
omitted(make, true, read, send, probe)
alternatives(make, true, read, send, probe)
"#,
  // A short circuit can write a temporary or set the frame size even
  // when the right operand never runs. A later lookup can observe both.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make()
  local value = {}
  weak[1] = value
  return value
end
local function read()
  collectgarbage()
  print(weak[1] ~= nil)
  return true
end
local function skip() end
local probe = setmetatable({}, { __index = function()
  local value = read()
  return value
end })
local function field(warm, make, probe, active, read)
  warm(make(), 3, 4)
  return { flag = active and (active or read()) }, probe.x
end
local function list(warm, make, probe, active, read)
  warm(make(), 3, 4)
  return probe.x, active and false and read(1, 2, 3), probe.x
end
local function branch(warm, make, probe, active, read)
  warm(1, (make()))
  if active and (active or read(1, 2, 3)) then return read() end
  return probe.x
end
local function guard(warm, make, probe, active, item)
  warm((make()))
  return active and item ~= nil and item ~= false and probe.x
end
local function literal(warm, make, probe, active, read)
  warm(1, make())
  if active and false and read(1, 2, 3) then return read() end
  return probe.x
end
literal(skip, make, probe, true, read)
field(skip, make, probe, true, read)
list(skip, make, probe, true, read)
branch(skip, make, probe, false, read)
guard(skip, make, probe, true, {})
"#,
  // The function and earlier arguments can overwrite the last reference
  // before a lookup. A key selected above a local has its own result slot.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function watch(v) weak[1] = v end
local function make()
  local v = {}
  watch(v)
  return v
end
local function read()
  collectgarbage()
  print(weak[1] ~= nil)
  return true
end
local probe = setmetatable({}, { __index = read, __newindex = read })
local function ignore() end
local function argument(warm, make, probe, active, report)
  warm(make(), 3, 4)
  if active then
    local key = probe.x
    return report(1, 2, key)
  end
end
local function list(warm, make, probe)
  warm(make(), 3, 4)
  local key = probe.x
  return { 1, 2, key }
end
local function store(warm, make, probe)
  warm(make(), 3, 4)
  local flag = probe.x
  probe.flag = flag and 1
end
local function choice(make, probe)
  do local a, b = 1, make() end
  local key = probe[probe.x]
  return probe[key or 1]
end
local function index(watch, make, read, probe)
  do local a, b = 1, make() watch(b) end
  local key = read()
  return probe[key]
end
argument(ignore, make, probe, true, ignore)
list(ignore, make, probe)
store(ignore, make, probe)
choice(make, probe)
index(watch, make, read, probe)"#,
  // A TEST can consume a negation. The remaining NOT may overwrite a
  // previous result before __index runs. Moving a conversion to the
  // other side of a short circuit changes which lookup observes it.
  r#"local box = setmetatable({}, { __mode = "v" })
local trace = ""
local function probe()
  collectgarbage()
  if box[1] == nil then trace = trace .. "E" else trace = trace .. "L" end
  return true
end
local row = setmetatable({}, { __index = probe })
local function make() return {} end
local function guarded(box, make, row, active)
  box[1] = make()
  if not not active and row.x == true then return 1 end
  return 0
end
local function result(box, make, row, active)
  box[1] = make()
  return row.x, not not (active and row.x == row.y), row.x
end
local function pair(box, make, row, active)
  box[1] = make()
  local s = not not (active or row.x) or not not (box and row.y)
  return row.x, s
end
assert(guarded(box, make, row, 1) == 1)
assert(result(box, make, row, 1))
assert(pair(box, make, row, false))
assert(trace == "ELLEELL")"#,
  r#"local t = setmetatable({}, { __mode = "v" })
local item = {}
t[1] = item
assert(item == t[1])
item = nil
collectgarbage()
assert(t[1] == nil)"#,
  r#"local function check(clear)
  local t = setmetatable({}, { __mode = "k" })
  local item = {}
  t[item] = true
  if clear then item = nil end
  collectgarbage()
  assert((next(t) == nil) == clear)
end
check(true)
check(false)"#,
  r#"local t = setmetatable({}, { __mode = "v" })
local a, b = {}, {}
t[1], t[2] = a, b
a, b = nil, nil
collectgarbage()
assert(next(t) == nil)"#,
  r#"local t = setmetatable({}, { __mode = "v" })
local a, b = {}, {}
t[1], t[2] = a, b
assert(a == t[1] and b == t[2])
a = nil
b = nil
collectgarbage()
assert(next(t) == nil)"#,
  r#"local function check(clear)
  local t = setmetatable({}, { __mode = "v" })
  local item = {}
  t[1] = item
  for i = 1, 2 do
    if clear then item = nil end
    collectgarbage()
    assert((t[1] == nil) == clear)
  end
end
check(false)
check(true)"#,
  r#"local function check(clear)
  local t = setmetatable({}, { __mode = "v" })
  local item = {}
  t[1] = item
  if clear then item = {} end
  collectgarbage()
  assert((t[1] == nil) == clear)
end
check(false)
check(true)"#,
  r#"local function check(clear)
  local t = setmetatable({}, { __mode = "v" })
  local item = {}
  t[1] = item
  if clear then item = nil assert(item == nil) end
  collectgarbage()
  assert((t[1] == nil) == clear)
end
check(false)
check(true)"#,
  // Return expressions and assignments can reuse part of an earlier
  // call's result group. A mixed nil write must still reach every slot.
  r#"function Arm(flag, make, save)
  if flag then
    do local x = make() save(x) end
    local result
    save(result)
    return result
  end
end

function Context(flag, make, probe)
  if flag then
    do local a, b = 1, make() end
    local result
    result = probe[probe.x]
    return result
  end
end

function Mixed(flag, make, probe, save)
  if flag then
    do local x = make() save(x) end
    local result, unused
    result = probe[probe.x]
    return result
  end
end

function Iteration(make, probe, save)
  for i = 1, 1 do
    do local x = make() save(x) end
    local result, unused
    result = probe[probe.x]
    return result
  end
end

function Shorter(make, probe)
  do local x, y, z = make() end
  local result
  result = probe.fn()
  return result
end

function Two(make, probe)
  do local x, y, z = make() end
  local result, tmp
  result = probe[probe.x]
  return result
end

function Key(make, probe)
  make(1, 2, 3)
  local result
  return probe[result or probe.x]
end

function Choice(make, probe)
  do local a, b = 1, make() end
  local result
  return result or probe[probe.x]
end

function Guard(warm, make, probe, yes)
  do local x, y = warm(make()) end
  local result = nil
  if not yes then result = 1 end
  result = probe[probe.x]
  return result
end

function Width(watch, make, probe)
  do local a local x = make() watch(x) end
  local result, dummy1, dummy2 = nil, 1, 2
  result = probe.x
  return result
end

function Offset(warm, make, probe)
  do local x, y = warm(make()) end
  local dummy = true
  local result
  result = probe.x
  return result
end

function Neighbors(emit, make, probe)
  emit(1)
  do local x, y end
  local result, tmp
  result = probe.fn()
  return result
end
local function make() return 1, 2, 3 end
local function discard() end
local probe = { x = "k", k = 17, fn = function() return 33, 41 end }
assert(Arm(true, make, discard) == nil)
assert(Context(true, make, probe) == 17)
assert(Mixed(true, make, probe, discard) == 17)
assert(Iteration(make, probe, discard) == 17)
assert(Shorter(make, probe) == 33 and Two(make, probe) == 17)
assert(Key(make, probe) == 17 and Choice(make, probe) == 17)
assert(Guard(make, make, probe, true) == 17)
assert(Guard(make, make, probe, false) == 17)
assert(Width(discard, make, probe) == "k")
assert(Offset(make, make, probe) == "k")
assert(Neighbors(discard, make, probe) == 33)

-- A nested lookup can observe a live slot (L) before it is overwritten,
-- then an empty weak table (E) on the next lookup.
local w = setmetatable({}, { __mode = "v" })
local function observed()
  local v = {}
  w[1] = v
  return v, v, v
end
local function warm(x) return x, x end
local trace = ""
local lookup = setmetatable({}, { __index = function(_, key)
  collectgarbage()
  trace = trace .. (w[1] and "L" or "E")
  if key == "fn" then return function() return 33 end end
  return 17
end })
local function check(expected)
  assert(trace == expected, trace)
  trace = ""
end

Context(true, observed, lookup)
check("LE")
Shorter(observed, lookup)
check("L")
Two(observed, lookup)
check("LE")
Key(observed, lookup)
check("LL")
Choice(observed, lookup)
check("LE")
Guard(warm, observed, lookup, true)
check("LE")
Guard(warm, observed, lookup, false)
check("LE")
Offset(warm, observed, lookup)
check("E")"#,
  // CONCAT uses consecutive operands even when its result goes into
  // the first slot. These lookups collect after the previous group ends.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function make()
  local item = {}
  weak[1] = item
  return item
end
local function watch(item) weak[1] = item end
local function check()
  collectgarbage()
  return weak[1] and "live" or "empty"
end
local probe = setmetatable({}, { __index = check, __concat = check })
local function previous(watch, make, probe)
  do
    local a, x = 1, make()
    watch(x)
  end
  local message = "a" .. "b" .. "c" .. "d"
  return probe.x, message
end
local function entry(watch, make, probe)
  do
    local a
    local x = make()
    watch(x)
  end
  local message = "a" .. "b" .. "c" .. "d"
  return probe.x, message
end
local function copied(watch, make, probe)
  do
    local a = watch
    local x = make()
    watch(x)
  end
  local message = "a" .. "b" .. "c" .. "d"
  return probe.x, message
end
local function replace(warm, make, probe)
  do local x, y = warm(make()) end
  local t = probe
  t["a" .. probe .. "b" .. "c"] = probe.x
  return t
end
local function warm() end
for _, fn in ipairs({ previous, entry, copied }) do
  local seen, message = fn(watch, make, probe)
  assert(seen == "empty" and message == "abcd", seen)
end
assert(replace(warm, make, probe) == probe)
assert(rawget(probe, "aempty") == "empty")"#,
  // The final string operand clears the previous item. Even a table
  // key can expose this difference if it becomes an immediate operand.
  r#"local w = setmetatable({}, { __mode = "v" })
local function make()
  local item = {}
  w[1] = item
  return item
end
local probe = setmetatable({}, { __index = function()
  collectgarbage()
  return w[1] and "L" or "E"
end })
local function result(make, probe)
  do local a, b, c = 1, 2, make() end
  local s = "a" .. "b" .. "c"
  return probe.x, s
end
local function key(make, probe)
  do local b = make() end
  return probe["a" .. "b"]
end
local function tail(make, probe)
  do local a, b, c = 1, 2, make() end
  return "a" .. "b" .. "c", probe.x
end
local status, value = result(make, probe)
assert(status == "E" and value == "abc")
assert(key(make, probe) == "E")
value, status = tail(make, probe)
assert(status == "E" and value == "abc")"#,
  // The last argument to watch can outlive the call in an unused slot.
  // The first lookup observes the size of the enclosing frame. The next
  // two lookups also depend on where the new operands are evaluated.
  r#"local weak = setmetatable({}, { __mode = "v" })
local box = setmetatable({}, { __mode = "kv" })
local function watch(v)
  weak[1] = v
end
local function make()
  local value = {}
  watch(value)
  return value
end
local trace = ""
local probe = setmetatable({}, { __index = function()
  collectgarbage()
  local mark = weak[1] and "L" or "E"
  trace = trace .. mark
  return mark
end })
local function discard() end
local function before(discard, make, probe)
  discard(make(), 3, 4)
  return probe.x, "a" .. "b" .. "c" .. "d", probe.x
end
local function after(box, make, probe)
  box.a = make()
  local a = probe.x
  local b, c = 1, 2
  return probe.x .. probe.y .. "a" .. "b" .. "c" .. "d"
end
local left, text, right = before(discard, make, probe)
assert(left == "L" and text == "abcd" and right == "E" and trace == "LE", trace)
trace = ""
text = after(box, make, probe)
assert(text == "LEabcd" and trace == "LLE", trace)"#,
  // An explicit final nil goes directly into key. Omitting it would
  // make Lua clear the temporary that still holds make's table.
  r#"local weak = setmetatable({}, { __mode = "v" })
local box = setmetatable({}, { __newindex = function()
  collectgarbage()
  assert(weak[1] ~= nil)
end })
local function run(make, input)
  local out = make(input)
  local key, slot, saved = input.key, 4, input.seed
  out[key], key = input.first, nil
  return out, slot, key, saved
end
local function make(input)
  local a, b, c, d = 1, 2, 3, 4
  local v = {}
  weak[1] = v
  return box, v
end
local out, slot, key, saved = run(make, { key = "x", seed = "s", first = "f" })
assert(out == box and slot == 4 and key == nil and saved == "s")"#,
  // The excess nil overwrites make's temporary before the table store.
  r#"local weak = setmetatable({}, { __mode = "v" })
local box = setmetatable({}, { __newindex = function()
  collectgarbage()
  assert(weak[1] == nil)
end })
local function run(make, input)
  local out = make(input)
  local key, slot, saved = input.key, 4, input.seed
  out[key], key = nil, input.first, nil
  return out, slot, key, saved
end
local function make(input)
  local a, b, c, d, e = 1, 2, 3, 4, 5
  local v = {}
  weak[1] = v
  return box
end
local out, slot, key, saved = run(make, { key = "x", seed = "s", first = "f" })
assert(out == box and slot == 4 and key == "f" and saved == "s")"#,
  // The first write to reserved clears the slot used by GetMarker's
  // local table. The later update occurs after the observable lookup.
  r#"function Apply(actor)
  local marker = actor.GetMarker(29, 0)
  if not marker then return end
  local charges = marker.customValue % 4
  local limit = 1
  local reserved = 1
  if actor.GetOptionLevel(73) == 1 then
    limit = 2
    reserved = 2
  end
  if charges >= limit then return end
  return Collect(actor, charges)
end
local weak = setmetatable({}, {__mode="v"})
local actor = setmetatable({}, {__index = function(_, k)
  collectgarbage()
  assert(k == "GetOptionLevel" and weak[1] == nil)
  return function() return 1 end
end})
local marker = { customValue = 8 }
function actor.GetMarker(id, level)
  local obj = {}
  weak[1] = obj
  return marker
end
function Collect(actor, n)
  collectgarbage()
  return n, weak[1] and "L" or "E"
end
local amount, status = Apply(actor)
assert(amount == 0 and status == "E")"#,
];

pub const CASES: &[&str] = &[
  // A guard that returns a local can still reserve slots above it.
  // Check the result count when the other path returns a call directly.
  r#"local function pick(src, key, ready, ...)
  local result
  if ready or key then
    result = key or src.key
    return result
  end
  return src.default
end
local function compare(src, key, ready)
  local equal
  if ready then
    equal = src.key == key
    return equal
  end
  return ready
end
local function from_call(run, open, flag, ...)
  local first, next_value
  if run(flag, open()) then
    next_value = ...
    return next_value
  end
  return open()
end
local function capture(enabled, data)
  local result, spare
  if enabled then
    result = function() return data end
    return result
  end
  return enabled
end
local src = { key = "a", default = "b" }
local function open() return 7, 8 end
for _, ready in ipairs({ true, false }) do
  print(pick(src, false, ready), pick(src, "c", ready))
  print(compare(src, "a", ready), compare(src, "b", ready))
  print(from_call(function(value) return value end, open, ready, 1, 2))
  local get = capture(ready, 9)
  print(get and get())
end"#,
  // A failed test can bypass several false clauses. Recover the jump
  // that separates each arm, even when a closure or break ends it.
  r#"local function dispatch(a, b, emit)
  if a then emit(1)
  elseif false then emit(2)
  elseif false then emit(3)
  elseif b then emit(4)
  else emit(5) end
end
-- Both Lua 5.1 compilers can leave a bare jump over a nonempty
-- fallback. Only the older compiler also uses it for literal false.
local function skipped(a, b, emit)
  if a then emit(10)
  elseif true then
  elseif b then emit(11)
  else emit(12) end
end
local function stopped(a, b, emit)
  for i = 1, 3 do
    if a or b then break
    elseif false then emit(6)
    else emit(i) end
    emit(7)
  end
end
local function choose(a, save)
  if a then
    local x = 1
    save(function() return x end)
    x = 2
  elseif false then
  else
  end
end
local function final(a, emit)
  if a then emit(8)
  elseif true then emit(9)
  else end
end
local function threaded(a, emit)
  if a then
    if false then else emit(10) end
  else
    emit(11)
  end
end
local f
choose(true, function(v) f = v end)
print(f())
for _, a in ipairs({false, true}) do
  final(a, print)
  threaded(a, print)
  for _, b in ipairs({false, true}) do
    dispatch(a, b, print)
    skipped(a, b, print)
    stopped(a, b, print)
  end
end"#,
  // In Lua 5.1.2, exposing "true or value" at the start of the arm
  // can turn the earlier test into a copy of value instead of true.
  r#"local function nested(value, probe, emit, row, ...)
  local result
  if value or probe(1, value) and false then
    result = not value or (true or value)
  else
    result = row.y and false
  end
  emit(result)
  return value, row.y, 1, ...
end
local function argument(value, probe, emit, row, ...)
  local result
  if value or probe(1, value) and nil then
    result = value and (true or ...)
  else
    result = row.y and false
  end
  emit(result)
  return value, row.y, 1, ...
end
for _, run in ipairs({ nested, argument }) do
  for _, value in ipairs({ false, true, 0, "ok" }) do
    print(run(value, print, print, { y = value }, "arg"))
  end
end"#,
  // A shared comparison reads the same binding whether the other
  // path reaches it after a call or skips that call entirely.
  r#"local function check(item, accept, out, obj)
  local flag = (obj.x and true or false) and not not accept(item) or item == false
  out(flag)
end
local function accept(value)
  print("test", value)
  return value
end
for _, enabled in ipairs({false, true}) do
  local obj = { x = enabled }
  check(false, accept, print, obj)
  check("ok", accept, print, obj)
end"#,
  // A statement call discards its result. A conditional call must also
  // leave the earlier reference untouched when the call is skipped.
  r#"local seen = setmetatable({}, { __mode = "v" })
local function make()
  local a, b, c, d = 1, 2, 3, 4
  local object = {}
  seen[1] = object
  return object
end
local function read()
  collectgarbage()
  return seen[1] ~= nil
end
local function check(active, mk, row, box)
  box.x = mk(1)
  if active and mk(2) then end
  return row.x, box.x ~= nil
end
local function equal(mk, row)
  if mk(1) then return row.x end
  return row.x
end
local function adjust(yes, mk, row)
  if (mk(1) or yes) == false then end
  return row.x
end
local row = setmetatable({}, { __index = read })
local box = setmetatable({}, { __mode = "v" })
print(check(false, make, row, box))
print(check(true, make, row, box))
print(equal(make, row))
print(adjust(true, make, row))"#,
  // A skipped arm can still determine the top of the frame. Compare the
  // observations on each VM because literal tests differ across compilers.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function watch(value) weak[1] = value end
local function make()
  local value = {}
  watch(value)
  return value
end
local function read()
  collectgarbage()
  return weak[1] ~= nil
end
local function run(probe, mk)
  if mk() and false then error("unexpected") end
  return probe.x
end
local function loop(probe, mk)
  while mk() and false do error("unexpected") end
  return probe[probe.x]
end
local function clear(probe, mk)
  if not mk() or false then end
  return probe.x
end
local function lookup(probe, source)
  if not not source.object then end
  return probe.x
end
local probe = setmetatable({}, { __index = read })
print(run(probe, make))
print(loop(probe, make))
print(clear(probe, make))
print(lookup(probe, setmetatable({}, { __index = make })))"#,
  // A lookup can observe how much space remains above a previous
  // call. Later dead locals can set the high point of the frame.
  r#"local weak = setmetatable({}, { __mode = "v" })
local function run(warm, make, probe, enabled)
  warm(1, (make()))
  local a = probe.x
  local b, c = 1, 2
  return enabled and true or false
end
local function watch(t) weak[1] = t end
local function make()
  local t = {}
  watch(t)
  return t
end
local function read()
  collectgarbage()
  print(weak[1] ~= nil)
end
local probe = setmetatable({}, { __index = function(_, key)
  local result = read()
  return result
end })
print(run(function() end, make, probe, true))"#,
  // A constructor and the value returned to the caller use adjacent
  // slots. The caller can observe their contents during a store.
  r#"local weak = setmetatable({}, { __mode = "v" })
local box = setmetatable({}, { __newindex = function()
  collectgarbage()
  print(weak[1] ~= nil)
end })
local function run(make, input)
  local out = make(input)
  local key, slot, saved = input.key, 4, input.seed
  out[key], key = input.first, nil
  return out, slot, key, saved
end
local function make(input)
  local a, b, c, d = 1, 2, 3, 4
  local v = {}
  weak[1] = v
  return box
end
run(make, {key = "x", seed = "s", first = "f"})"#,
  // The literal consumed by a test can clear the last reference before
  // a table lookup runs a collection. The result depends on the dialect.
  r#"local box = setmetatable({}, { __mode = "v" })
local function run(make, t, left, right, read)
  t.item = make()
  if left == right and true or false then return read() end
  return right.x
end
local function read()
  collectgarbage()
  return box.item == nil
end
local right = setmetatable({}, { __index = read })
print(run(function() return {} end, box, {}, right, read))"#,
  // A double negation assigned to a previous binding can introduce
  // a temporary that writes over the object one instruction too soon.
  r#"local box = setmetatable({}, { __mode = "v" })
local function run(t, source, read, flag)
  do
    local n = 1
    local object = source.value
    t.item = object
  end
  local enabled = flag and true or false
  return read.x, enabled
end
local source = setmetatable({}, { __index = function() return {} end })
local read = setmetatable({}, {
  __index = function()
    collectgarbage()
    return box.item ~= nil
  end
})
print(run(box, source, read, true))"#,
  // One clear can initialize locals and prepare a later store. Extra
  // lookups still run to completion before any of the stores.
  r#"function Staged(make, row, probe)
  local out = make(row)
  local key, n, y = row.key
  out[key], y = nil
  return probe.x, out, n, key, y
end
function Clearing(make, row, probe)
  local out = make(row)
  local key, n, y = row.key
  key, n = nil, nil
  return probe.x, out, n, key, y
end
function Spare(make, row, probe)
  local out = make(row)
  local key, n, y = row.key, 4, row.seed, nil
  out[key], key = probe.i
  return out, n, key, y
end
function Extra(make, row, probe)
  local out = make(row)
  local key, n, y = row.key, 4, row.seed
  out[key] = row.first, probe.i
  return out, n, key, y
end
function Parallel(make, row, probe)
  local out = make(row)
  local key, n, y = row.key, 4, row.seed
  out[key], key = row.first, nil, probe.i
  return out, n, key, y
end
function Store(make, row, probe)
  local out = make(row)
  local key, n, y = row.key, 4, row.seed
  out[key], y = nil, nil
  return out, n, key, y
end
local order = ""
local function write(_, key, value)
  assert(key == "x")
  order = order .. tostring(value)
end
local probe = setmetatable({}, { __index = function(_, key)
  order = order .. key
  return 8
end })
local box = setmetatable({}, { __newindex = write })
local row = { key = "x", seed = "s", first = "f" }
local function make(input) assert(input == row) return box end
local p, obj, n, k, y = Staged(make, row, probe)
assert(order == "nilx" and p == 8 and obj == box and not n and k == "x" and y == nil)
p, obj, n, k, y = Clearing(make, row, probe)
assert(order == "nilxx" and p == 8 and obj == box and n == nil and k == nil and y == nil)
obj, n, k, y = Spare(make, row, probe)
assert(order == "nilxxi8" and obj == box and n == 4 and k == nil and y == "s")
obj, n, k, y = Extra(make, row, probe)
assert(order == "nilxxi8if" and obj == box and n == 4 and k == "x" and y == "s")
obj, n, k, y = Parallel(make, row, probe)
assert(order == "nilxxi8ifif" and obj == box and n == 4 and k == nil and y == "s")
obj, n, k, y = Store(make, row, probe)
assert(order == "nilxxi8ififnil" and obj == box and n == 4 and k == "x" and y == nil)
print(order)"#,
  // The final call declares both results read by the until condition.
  r#"local function untilChanged(pair, t)
  local a, b = pair(t)
  local n = 1
  repeat
    n = n + 1
    t[n] = true
    local first, second = pair(t)
  until first ~= a or second ~= b
end
local t = {}
untilChanged(function(t) return t[3], t[4] end, t)
print(t[2], t[3], t[4])"#,
  // A call copied into y is an update before the captured declarations.
  r#"local function id(v) return v end
if id(true) then
  local x = id(3)
  print(x)
  local y = id(4)
  print(y)
  y = id(6)
  local a = id(y)
  print(a)
  local b = id(8)
  local c = id(1)
  local function inspect() return b, c end
  print(inspect())
end"#,
  // A new closure starts below a loop counter. A captured table then
  // occupies the counter's slot and shares the closure's closing level.
  r#"do
  local a, b = 2, 3
  print(a, b)
end
do
  local function twice(n) return n * 2 end
  do
    local count = 0
    for _ in pairs({11, 12, 13}) do count = count + 1 end
    print(twice(count))
  end
  local list = {4, 5, 6}
  for k, v in ipairs(list) do print(k, v) end
  local function use(i) return twice(i), list[i] end
  print(use(2))
end"#,
  // The table reserves the second slot of an earlier call's results.
  r#"do
  local a,b = pcall(tonumber, "3")
  print(a, b)
  local x,y = pcall(tonumber, "7")
  print(x, y)
end
local s = "abc"
local bytes = {string.byte(s, 1, -1)}
for i=1,#s do print(i,bytes[i]) end
print(s, bytes[1])"#,
  // The block gives the break its own jump after the test.
  r#"local function run(n)
  local i = 0
  while true do
    i = i + 1
    if i == n then do break end end
  end
end
run(3)"#,
  // The lower right operand predates the calculation on the left.
  r#"local x, y = 3, 5
y = (x + 8) + y
print(x, y)"#,
  // A literal on the left can be loaded after the computed right side.
  r#"local function scale(x)
  return 1 - 2*x
end
print(scale(3))"#,
  // The captures reuse two slots previously filled by one call.
  r#"do
  local i, j = pcall(tonumber, "9")
  print(i, j)
end
do
  local first = false
  local second = {}
  local function change()
    first = true
    second[1] = 4
  end
  change()
  print(first, second[1])
end
print(7)"#,
  // Lua 5.1 can replace a captured function directly in its local.
  r#"local f = function() return 4 end
local read = function() return f() end
print(read())
f = function() return 5 end
print(read())"#,
  // A conditional argument follows a group of copied call results.
  r#"local function inputs() return 5, 6 end
local function fold(p, q) return p + q, p end
local a, b, c, d = inputs()
a, b, c, d = fold(inputs()), fold(inputs())
print(a == b and c ~= nil and d == nil)"#,
  // The final target was unchanged. Its predecessor took one vararg.
  r#"local function rotate(x, y, z, ...)
  x, y, z = x + 4, ..., z
  print(y == ..., x, z)
  return x, y, z
end
print(rotate(5, 6, 7, 8, 9))"#,
  // A later closure captures slots previously used for two call results.
  r#"local function collect(pair)
  local saved = {}
  do
    local first = 7
    do
      local second = first + 5
      local a, b = pair(second)
      print(a, b)
      saved[2] = function() return second end
    end
    saved[1] = function() return first end
  end
  print(saved[1](), saved[2]())
  local left, mid, right = 1, 2, 3
  local function cb() return left, right end
  print(cb())
end
collect(function(x) return x * 2, x * 3 end)"#,
  // A shorter scope must keep its parallel declaration inside the block.
  r#"local function run(get)
  do
    local n = get and 3 or 7
    local a, b = get(n)
    print(a, b, n)
  end
  do
    local v = get(6)
    local a, b = get(7)
    print(v, a, b)
  end
  print(3)
  local ignored = 6
  local last = 12
  local function cb() return last end
  print(cb())
end
run(function(x) return x, x + 1 end)"#,
  // A closure used in the call captures a local below the call frame.
  r#"local function wrap(build)
  do
    local first = {}
    local result = build({}, {get = function() return first[1] end})
    print(result())
    local second = 9
    local f = function() return second end
    print(f())
  end
  print("end")
end
wrap(function(_, t) return t.get end)"#,
  // The field receiver reuses the first table's slot before a new
  // table gets captured in the same register.
  r#"local function info(get)
  do
    local t = {}
    for i = 1, 5 do t[i] = i * i end
    local b = get(t)
    print(b)
  end
  _G.flag = 3
  local t = {}
  local function read() return t[1] end
  print(read())
end
info(function(t) return t[5] end)"#,
  // A copied receiver stays allocated across the call and field store.
  r#"local function assign(t, name, update)
  local target = t
  target[name] = update()
  return t[name]
end
print(assign({}, "ready", function() return true end))"#,
  // Evaluating the key changes which table the global refers to.
  r#"local function update(key)
  local target = Current
  target[key()] = 42
  return Current[Selected]
end
local original = {}
Current, Selected = original, "id"
local function swap()
  Current = {id=17}
  return Selected
end
print(update(swap), original.id)"#,
  // Both comparison operands stay below the selected value's temporary.
  r#"local function choose(a, b, x, y)
  local value
  if not value then
    local left = a[x] or 0
    local right = b[y] or 0
    value = left < right and a and a.value or b.default[y]
  end
  return value
end
print(choose({1, value=7}, {2}, 1, 1))"#,
  // A final copy out of a short-circuit expression preserves its result slot.
  r#"local function select_value(cond, prev, row)
  if cond then
    local value = row.x or row.y
    prev = value
  end
  return prev
end
print(select_value(true, 0, {y=3}))"#,
  // A parallel store and a following literal assignment reuse the loop frame.
  r#"local function save(items, emit)
  do
    local a, b = 0, 1
    local xs, ys = {}, {}
    for i, item in ipairs(items) do
      xs[i], ys[i] = a, b
      a, b = 0, item
      emit(xs[i], ys[i])
    end
  end
  local n = emit(12)
  for _, item in ipairs(items) do emit(n, item) end
end
save({4, 9}, function(...) print(...) return 3 end)"#,
  // An upvalue lookup uses the receiver slot of a computed key.
  r#"local t = {k = 7}
local function lookup(item, result)
  local enabled = item.test
  result = t[item.section.key]
  return result, enabled
end
print(lookup({section={key="k"}, test=true}))"#,
  // The until comparison still runs in the scope of both body locals.
  r#"local function read(state, get)
  local n
  repeat
    local row = get(state)
    if not row then break end
    local key = row.key
    if not key then break end
    n = row.value
    print(key, n)
  until n >= state.limit
end
read({limit=3}, function() return {key="x", value=5} end)"#,
  // An outer record key can first be read in a deeply nested value.
  r#"local function use(t) print(t.a.b.y.c.x) end
use({a={b={y={c={x="one"}}, z={b={x="one"}}, other={b={x="one"}}}}})"#,
  // An upvalue key can precede its table in a parallel assignment.
  r#"local a,b,key = {},{},"part"
local function clear()
  a[key], b[key] = nil, nil
end
clear()
print(a[key],b[key])"#,
  // The call producing a key precedes the call producing the stored value.
  r#"local state = {}
local function save(input, value)
  local key = input()
  state[key] = value()
  print(type(state))
end
save(function() return "k" end,function() return 5 end)
print(state.k)"#,
  // The nil operand precedes the call in constant order.
  r#"local function empty(t)
  return nil == next(t)
end
print(empty({}),empty({1}))"#,
  // A copied local and its parameter have different lifetimes.
  r#"local function check(value)
  local other = value
  if not other then other = 7 end
  print(other)
end
check(false)"#,
  // The second choice tests the completed result of the first.
  r#"local function choose(ok, obj, f, t)
  local value = ok and obj.x == 0 and f(obj)
  t = value or t
  return t
end
print(choose(true,{x=0},type,"empty"))"#,
  // Overflowing literals load both infinities directly.
  r#"print(1e999, -1e999)"#,
  // An earlier assignment and a later loop declaration reuse a result frame.
  r#"local function process(read)
  local a,b,status
  repeat
    a,b = read(3,4)
  until a
  print(a,b)
  while true do
    status = read(1)
    print(status)
    local id, count = read(4,6)
    if id then return count end
  end
end
print(process(function(...) return ... end))"#,
  // The implicit return still records both locals after two explicit exits.
  r#"local function less(x, y, f)
  local a = f(x)
  local b = f(y)
  if a < b then return x else return y end
end
print(less("a","bc",string.len))"#,
  // A method can consume a choice inside a compound loop condition.
  r#"local function trim(lines, first, last)
  while last > first and (lines[last] or ""):match("^%s*$") do
    last = last - 1
  end
  return last
end
print(trim({"x", " "},1,3))"#,
  // Two comparisons guard a pair of calls with their own fallback.
  r#"local function pick(row,f,g)
  return (row.kind == 1 or row.kind == 2) and (f(row) or g(row))
end
print(pick({kind=2}, function() end, type))"#,
  // The key is computed after selecting the receiver.
  r#"local function get(args, t)
  local item = not args[2] and t.key and (t.map or {})[t.key]
  if item then return item end
end
print(get({}, {map={x=6}, key="x"}))"#,
  // Two consecutive skips over breaks belong to different conditions.
  r#"local function scan(rows)
  local i = 1
  while i <= #rows do
    local row = rows[i]
    if row then
      if row.left or row.right then
        print(i)
        if row.done then i=i+1 else break end
      else break end
    else i=i+1 end
  end
  return i
end
print(scan({{left=true,done=true}, {}}))"#,
  // The right operand can change a captured left operand before subtraction.
  r#"local function run(install, now, get)
  local result
  do
    local deadline
    install(function(t) deadline = t end)
    while true do
      local timeout = deadline and deadline - now() or 0
      result = get(timeout)
      if result then break end
    end
  end
  return result
end
local update
print(run(function(set) update = set set(7) end,
  function() update(11) return 3 end, tostring))"#,
  // The tested field stays bound while the first constructor is allocated.
  r#"local function group(list, read)
  local out
  while true do
    local key = list[read()]
    if key ~= "a" then break end
    if not out then out = { count=0 } end
    out.count = out.count + 1
  end
  return out.count
end
local i=0
print(group({"a","a","b"},function() i=i+1 return i end))"#,
  // The inner break and the enclosing else-break have separate exits.
  r#"local function choose(a, stop)
  local i=1
  while true do
    local x = a[i]
    if x then
      if x.done then
        if stop then break end
        i=i+2
      else
        i=i+1
        if stop then print(i) end
      end
    else
      break
    end
  end
  return i
end
print(choose({ {},{done=true} },true))"#,
  // An inner while and its enclosing for can share a header.
  r#"local function scan(list)
  for i=1,#list do
    while true do
      local pos = list[i]:find("x")
      if not pos then break end
      print(pos)
      list[i]=list[i]:sub(pos+1)
    end
  end
end
scan({"x","axx"})"#,
  // A captured initializer can short-circuit on a field read.
  r#"local function bind(t,save)
  for _,obj in ipairs(t) do
    local tag = obj.id
    local high = obj.ok and obj.x > obj.y
    save(function() return obj.id,tag,high end)
  end
end
bind({{id=1,ok=true,x=3,y=2}, {id=2}},function(f) print(f()) end)"#,
  // A jump over the else arm still closes its captured local.
  r#"local function bind(t,save)
  for i=1,#t do
    local a=t[i]
    if a.stop then print(i)
    else
      local b=a.name
      if b then save(function() return a.id,b end) end
    end
  end
end
bind({{name="one",id=1},{stop=true}},function(f) print(f()) end)"#,
  // The guard reads a fresh local captured later in the iteration.
  r#"local function bind(get,save)
  while true do
    local a=get()
    if not a then break end
    local result={}
    local function cb() return a,result[1] end
    result[1]=a+2
    save(cb)
  end
end
local n=3
bind(function() n=n-1 if n>0 then return n end end,function(f) print(f()) end)"#,
  // A second parallel assignment reuses the swap's temporary slots.
  r#"local function exchange(list,i,j,k)
  if i<j then
    list[i],list[j]=list[j],list[i]
    if i==k then k=j end
    i,j=i+1,j-1
  end
  return i,j,k
end
local t={3,1}
print(exchange(t,1,2,2))
print(t[1],t[2])"#,
  // The inner break can reach a shared close for the outer iterator.
  r#"local function bind(t,check,save)
  for _,outer in ipairs(t) do
    for _,inner in ipairs(outer) do
      if outer.done or inner then
        local match=check(function() return inner end)
        if match then break else save(function() return outer[1],match end) end
      end
    end
  end
end
bind({{1,2},{3}},function(f) return f()==2 end,function(f) print(f()) end)"#,
  // Four closing jumps cover two arms, the loop body and the iterator.
  r#"local function install(keys,lookup,save)
  for _,key in ipairs(keys) do
    local cmd=lookup[key]
    if cmd then
      local flags=cmd.opts
      if #flags>0 then
        local n=#flags
        save(function() return key,cmd.id,flags[n] end)
      end
    end
  end
end
install({"a","b"},{a={id=3,opts={"v"}}},function(f) print(f()) end)"#,
  // A branch close can be threaded through the while loop's back edge.
  r#"local function bind(t,save)
  local i=1
  while i<=#t do
    local q=t[i]
    i=i+1
    if q.ready then save(function() return q.id end)
    else
      local extra=q.tag
      if extra then save(function() return q.id,extra end) end
    end
  end
end
bind({{id=1,ready=true},{id=2,tag="two"}},function(f) print(f()) end)"#,
  // The first capture in a declaration can be above its first slot.
  r#"local function install(t,save)
  for _,item in ipairs(t) do
    local a,b=item.x+1,item.y+1
    if a>0 then
      if item.ok then save(function() return item.x,b end)
      else print(a) end
    end
  end
end
install({{x=3,y=5,ok=true}},function(f) print(f()) end)"#,
  // The condition uses a temporary before the captured value is initialized.
  r#"local function bind(items, save, check)
  for _,item in ipairs(items) do
    if item.ready and item.tag then
      local name = item.tag
      if check(name) and check(item) then
        local value = item.id
        save(function() return item.tag, value end)
      end
    end
  end
end
bind({{ready=true,tag="a",id=2}},function(f) print(f()) end,tostring)"#,
  // A nested scan updates locals before the iteration's first closure.
  r#"local function scan(s)
  local pos=1
  while true do
    local at
    local start=pos
    while true do
      local a=s:find(":",start)
      if not a then break end
      if a>1 then at=a break end
      start=a+1
    end
    if not at then break end
    pos=at+1
    local item=s:match("%a+",pos)
    if not item then break end
    local key=item:lower()
    pos=pos+#item
    local ok=pcall(function() print(item,key) end)
    print(ok)
  end
end
scan(":a::One")"#,
  // A later update tests the joined result of the preceding choice.
  r#"local function choose(t)
  local n=(t.x or t.y) and tonumber(t.x) or 5
  n=n or 3
  return n+1
end
print(choose({x="8"}))"#,
  // A guarded return sees both results of an iteration's call.
  r#"local function keys(t,hidden)
  local prev
  return function()
    while true do
      local k, v=next(t,prev)
      prev=k
      if k==nil or not hidden[k] then return k,v end
    end
  end
end
local step=keys({1,2},{true})
print(step())
print(step())"#,
  // A break closes captured locals before leaving the loop.
  r#"local function bind(list,save)
  local i=0
  while true do
    i=i+1
    local x=list[i]
    save(function() return x end)
    if i==#list then break end
  end
end
bind({2,3}, function(f) print(f()) end)"#,
  // The closing jumps of an until test are distinct from a break.
  r#"local function bind(list,save)
  local i=0
  repeat
    i=i+1
    local x=list[i]
    save(function() return x end)
  until i==#list
end
bind({2,3}, function(f) print(f()) end)"#,
  // Two nested while loops share a header and have distinct exits.
  r#"local function scan(t, check)
  local i=0
  while true do
    while true do
      i=i+1
      local x=t[i]
      if x==nil or check(x) then break end
      if i>=#t then break end
      local y=t[i+1]
      if y==0 or check(y) then break end
    end
    if not t[i] then return i end
    print(t[i])
  end
end
print(scan({2,3,4},function(a) return a%2==1 end))"#,
  // Until sees the call's results before their slots become captured locals.
  r#"local function lines(next_line,read,save)
  repeat
    local text,err,rest=next_line()
    if text then print(text)
    elseif err~="again" then print(err) return
    else print(rest) return end
  until text==""
  print("done")
  local text=read()
  local a,b=read(text)
  save(function() return a,b end)
end
lines(function() return "" end,function() return 3,4 end,function(f) print(f()) end)"#,
  // Both arms introduce a call result before a group of captured declarations.
  r#"local function build(x,find)
  local a,b
  if x then
    local value=find(x)
    if value then a=value end
    b=x
  else
    local value=find(x)
    if value then b=value end
    a=x
  end
  local left,right
  local function use() return left,right end
  left,right=a,b
  return use
end
print(build(1,tostring)())"#,
  // A later call reuses the middle of a result group after two scalar declarations.
  r#"local function unpack_values(read, obj)
  do
    local a,b,c,d=read()
    if a then print(b,c,d) end
  end
  local flag=false
  local name=obj.name
  local x,y,z=read()
  print(flag,name,x,y,z)
end
unpack_values(function() return 1,2,3,4 end,{name="n"})"#,
  // A loop call reuses the upper slots of an earlier declaration.
  r#"local function parse(s)
  do
    local a,b,c,d=s:find("(%a+)(%d)")
    if a then print(b,c,d) end
  end
  local x,y
  local i=1
  while true do
    local a,b,c,d=s:find("(%a+)(%d)",i)
    if not a then break end
    x,y=c,d
    i=b+1
  end
  return x,y
end
print(parse("t3"))"#,
  // A closure returned above a nil group preserves the unused slots too.
  r#"local function build()
  local m=1
  print(m)
  local a,b,c,d,e
  return function(x) a=x b=a+1 d=b+1 e=d+1 return e end
end
print(build()(2))"#,
  // A nil declaration above a comparison keeps the arithmetic operand bound.
  r#"local function adjust(x,read)
  local r=x+1
  local n=x-1
  if n<0 then n=0 end
  local next_value
  local v=read()
  if v then next_value=v else return 0 end
  return r+next_value
end
print(adjust(4,function()return 2 end))"#,
  // The later closure keeps the guard's local below its own frame.
  r#"local function show(s, save)
  local i=1
  while i<=#s do
    local flag=s:match("^@",i)
    i=i+(flag and 1 or 0)
    local c=s:sub(i,i)
    save(function() return c end)
    i=i+1
  end
end
show("@xy",function(f) print(f()) end)"#,
  // A default operand belongs to the second term of a loop guard.
  r#"local function drain(t, read)
  while t.open or (t.index or 0)<#t do
    local ok,err=read(t)
    if not ok then return nil,err end
  end
  return 1
end
print(drain({4,6},function(t) t.index=(t.index or 0)+1 return true end))"#,
  // Consecutive loops can each bind a single result in the same slot.
  r#"local function repeat_steps(start, left, right)
  local current=start
  while true do
    local x=left(current)
    if not x then break end
    current=x
  end
  while true do
    local x=right(current)
    if not x then break end
    current=x
  end
  return current
end
print(repeat_steps(5,function(x) if x>2 then return x-1 end end,
  function(x) if x<6 then return x+1 end end))"#,
  // The intermediate result must occupy the same slot as the returned local.
  r#"local function scale(n, factor)
  local result
  if n > 0 then
    result = n + 1
    result = factor * result
  else
    result = n * factor + 1
  end
  return result
end
print(scale(3, 5), scale(-2, 7))"#,
  // A short-circuit assignment updates a local before a different fallback.
  r#"local function read(records, key)
  local map = records.aliases
  map = map and map[key]
  key = map or key
  return records[key]
end
print(read({aliases={a="b"}, b=9}, "a"), read({a=7}, "a"))"#,
  // The return frame starts one slot above the computed guard operand.
  r#"local limit = 5
local function latency(get, previous)
  while true do
    local n, kind, issue = get()
    if n then return n end
    if kind == "retry" then
      if issue then return nil, issue end
      local elapsed = get() - previous
      if elapsed > limit then return nil, "over " .. limit end
    else
      break
    end
  end
end
local i = 0
print(latency(function() i=i+1 if i==1 then return nil, "retry" end return 9 end, 2))"#,
  // An inverted continuation after a multi-result read is a direct break test.
  r#"local function consume(read)
  local total, token, done = 0
  while true do
    token, done = read()
    if done then break end
    total = total + token
  end
  return total
end
local n = 3
print(consume(function() n=n-1 return n, n==0 end))"#,
  // An earlier record and a later closure both have coincident test exits.
  r#"local function pair(get, set)
  return {
    read = not get and nil or function(k) return get(k) end,
    write = not set and nil or function(k,v) return set(k,v) end,
  }
end
local p = pair(tostring, function(k,v) return k+v end)
print(p.read(3), p.write(4, 5))"#,
  // Reusing a constant in a later field need not start a new statement.
  r#"local function make(a,b)
  if b == "" and not a then a = "" end
  return { first = a or b, last = b == "" and nil or b }
end
print(make(nil,"").last == "", make(1,2).last)"#,
  // A table created before a constructor retains its own allocation slot.
  r#"local function assemble(...)
  local items = { ... }
  local box = { items = items or {} }
  return box
end
print(assemble(4,5).items[2])"#,
  // A receiver can be nil and still reserve its slot after the field store.
  r#"local function declare()
  local receiver
  function receiver.test() end
  local after = {}
  return after
end
print((pcall(declare)))"#,
  // A shared fallthrough block is the first arm of the disjunction.
  r#"local function choose(flag, group, report)
  if flag or #(group.active or {}) == 0 then
    for _, item in ipairs(group.all or {}) do report(item) end
  else
    for _, item in ipairs(group.active) do report(item) end
  end
end
choose(false, {all={9}}, print)
choose(true, {all={4},active={6}}, print)"#,
  // A repeated fallback can leave the destination untouched before an update.
  r#"local function jump(t)
  local i=1
  while t[i] do
    i = (t[i].a and t[i].a()) or (t[i].b and t[i].b()) or i
    i = i + 1
  end
  return i
end
print(jump({{a=function() return false end,b=function() return 3 end}}))"#,
  // Boolean loads after an elseif ladder belong to its last expression.
  r#"local function classify(n, test, seen)
  local out
  local t=n.kind
  if t == "first" then
    out = test(4)
  elseif t == "second" then
    local i = 0
    while i <= #n do
      if test(i) then out = true break end
      i=i+1
    end
  else
    out = n.text:sub(1, 1) == t and test(n.id)
  end
  seen[t]=out
  return out
end
print(classify({kind="a",text="abc",id=7}, tostring, {}))"#,
  // A local kept on the truthy edge is updated before the field assignment.
  r#"local function update(t, read, fast)
  if not t.mode then
    local mode = read()
    if not mode then mode = fast and "quick" or "normal" end
    t.mode = mode
  end
end
local t={}
update(t, function() end, true)
print(t.mode)"#,
  // Both table assignments can jump straight back to the loop header.
  r#"local function select_range(active, item, n)
  while n > 0 do
    n = n-1
    if not active then
      active = { value = item }
    elseif not active.range and item then
      active = { value = active.value, range = { item } }
    else
      active = nil
    end
  end
  return active
end
print(select_range(nil, "yes", 2).range[1])"#,
  // Two choices meeting at a literal must retain the intermediate test.
  r#"local function revise(old, clear, save, record)
  local result = old and clear() or true
  result = result and save() or false
  record.updated=true
  return result
end
print(revise(true, function() return nil end, function() return 4 end, {}))"#,
  // A copied constructor and the previous value can share a fallback.
  r#"local function list(options)
  local out = {}
  if options.enabled then
    local v = options.tokens
    v = type(v) == "string" and {v} or v or {}
    if not (#v == 1 and v[1] == "") then
      for _,entry in ipairs(v) do out[entry] = true end
    end
  end
  return out
end
print(list({enabled=true,tokens="hi"}).hi)"#,
  // Parenthesized alternatives can supply the receiver of a method in a guard.
  r#"local function check(env)
  return env and env.get and (env.get("n") or (env.get("f") or ""):match("ok")) and true or false
end
print(check({get = function() return "found" end}), check({get = function() end}))"#,
  // A threaded truthy jump in Lua 5.1.2 carries the string to the return.
  r#"local function choose(t, x)
  return x and (t[x] or (t.alt or {})[x]) and true or false
end
print(choose({key="str"}, "key"), choose({}, false))"#,
  // Separate iterations can reuse a pair of slots cleared before both call arms.
  r#"local function collect(read, flag)
  local sum = 0
  local i = 1
  while true do
    local a,b = read(i)
    if not a then break end
    if flag then print(b) end
    sum = sum + b
    i = i + 1
  end
  i = 1
  while true do
    local name, value
    if flag then name, value = read(i, 2)
    else name, value = read(i) end
    if not name then break end
    sum = sum + value
    i = i + 1
  end
  i = 1
  while true do
    local name, value
    if flag then name, value = read(i, 3)
    else name, value = read(i) end
    if not name then break end
    sum = sum - value
    i = i + 1
  end
  return sum
end
print(collect(function(i, k) if i<=2 then return i, i*(k or 1) end end, true))"#,
  // A while condition and its body can reuse the previous block's locals.
  r#"local function visit(xs,read)
  local i=1
  do
    local a=i
    while a <= #xs and not xs[a] do a=a+1 end
    local b=read(xs,a)
    if b then print(a,b) end
  end
  while i<=#xs do
    if xs[i] then
      local a, b = read(xs,i)
      print(a)
      i=b
    else
      i=i+1
    end
  end
end
visit({1,2}, function(t,i) return t[i], i+1 end)"#,
  // A cleared result group can span a boundary between two nested scopes.
  r#"local function parse(read)
  do
    local a,b,c = read()
    if not a then return b,c end
  end
  local value
  do
    local err, code
    value,err,code=read()
    if not value then return err, code end
  end
  if value==1 then
    local ok,err,code=read()
    if not ok then return err,code end
  end
  return value
end
print(parse(function() return 1,2,3 end))"#,
  // An inner initializer spans both a released slot and newly allocated slots.
  r#"local function test(flag, read)
  do
    local ok,err,code=read()
    if not ok then return err,code end
  end
  local out
  if flag then
    local val=read()
    if val then
      local err, code
      out, err, code = read()
      if not out then return err,code end
    end
  end
  if not out then
    repeat
      local err,code
      out, err, code = read()
      if not out then return err, code end
    until out > 0
  end
  return out
end
print(test(false, function() return 1,2,3 end))"#,
  // The final local and a staged nil can share one clear in a parallel assignment.
  r#"local function clear(a,b)
  if a then a,b=nil,nil end
  return a,b
end
local function reset(t,b)
  if b then t.value, b = nil, nil end
  return t.value,b
end
print(clear(1,2))
print(reset({value=1}, 1))"#,
  // The call result is below all the return operands, including the first copy.
  r#"local function index(lines, row, start)
  local lead=lines[row]:sub(start,start)
  if lead=="*" then return nil end
  local last=lines[row]:find(" ",start)
  return row, (last or #lines[row]+1)-1
end
print(index({"abc def"},1,1))"#,
  // A local separates a while header from a break that shares its exit.
  r#"local t={state={start=0,duration=5}}
local function update(value) t.state.start=value end
local function advance(now)
  local state=t.state
  if not state or state.paused then return 0 end
  local count=0
  while t.state and t.state.status~="idle" and t.state.status~="done" and not t.state.paused do
    local left=t.state.duration-(now-t.state.start)
    if left>0 or count>=3 then break end
    update(t.state.start+t.state.duration)
    count=count+1
  end
  print(count)
end
advance(13)"#,
  // A second test overwrites the slot of the last condition in a loop header.
  r#"local function sum(t)
  local i, count = 1, 0
  while t[i] and t[i].kind == "ok" do
    local following = t[i+1]
    if not following then break end
    count = math.max(count, following.value)
    i = i+1
  end
  return count
end
print(sum({{kind="ok"},{value=1,kind="ok"}}))"#,
  // A nested constructor is built above the local receiving its fields.
  r#"local function add(t)
  local function record()
    local row = t.rows[#t.rows]
    row.ranges = {{t.start, t.stop}}
    t.pos = t.next
    return true
  end
  return record()
end
print(add({rows={{}}, start=1, stop=2}))"#,
  // A concatenation reads its first choice from below the operand list.
  r#"local function name(t)
  local active = t.enabled
  local label = (active and "+" or "-") .. t.name
  return label, t.name
end
print(name({name="lua"}))"#,
  // A fallback call starts above the slot tested before an outer update.
  r#"local function index(t, options)
  local line = t.line
  if not line then
    local reversed = (options.settings or {}).reversed
    line = reversed and 1 or math.max(1, #t.rows)
  end
  return line
end
print(index({rows={0,1}}, {}))"#,
  // A call on the left of fallback arithmetic also reveals the enclosing frame.
  r#"local function pick(t, next_value)
  local value = t.value
  if not value then
    local candidate = next_value(t)
    value = candidate or math.max(1, t.n) + 1
  end
  return value
end
print(pick({n=4}, function() end))"#,
  // The local inside an elseif occupies the slot used by the guard call.
  r#"local function pick(j, test, f)
  if j == 0 then
    return j
  elseif test(j) then
    local next_j = f(j)
    return (next_j or j) + 1
  end
end
print(pick(2, tostring, function() end))"#,
  // Indexing a call result and copying the field are distinct writes.
  r#"local function parse(s,split)
  if type(s) == "string" then
    local first = split(s)[1]
    s = first
  end
  return s
end
print(parse("x", function(x) return {x} end))"#,
  // Keep an earlier choice below a call with a compound argument.
  r#"local function describe(t, add)
  if t.name then
    local matched = t.name:match("^a") or t.name:match("^b")
    add("key" .. (matched and t.name:upper() or t.name))
  end
end
describe({name="a"}, print)"#,
  // The return reads the same slot after an in-place arithmetic update.
  r#"local function step(n, adjustment)
  local first = n+1
  local delta = adjustment or 2
  local value = math.floor(n)
  if first > 3 then
    value = value - first
  end
  value = value + delta
  return value
end
print(step(5,2))"#,
  // A temporary in the following condition fixes the slot of the increment.
  r#"local function calc(opts,s,v)
  local x = tonumber(s)
  local inc = v * math.floor(10 ^ (#s - opts.digits))
  x = x + inc
  if not opts.signed and x < 0 then x = 0 end
  return x
end
print(calc({digits=2},"14",2))"#,
  // Only the middle concatenation operand has a nil fallback guard.
  r#"local function show(o, append, suffix)
  append(o, ("%s" .. (o.skip and nil or "x") .. suffix(o)):format(7))
end
show({skip=true}, function(t,s) print(s) end, function() return "-" end)"#,
  // Updating lower locals does not release the choice before a nested loop.
  r#"local function find(text, n)
  local i, count = 1, 0
  while i<=#text do
    local c = text:sub(i,i)
    if c == "|" then
      local prev = i>1 and text:sub(i-1,i-1) or ""
      if prev ~= "-" then
        count=count+1
        if count == n then
          i=i+1
          while i<=#text and text:sub(i,i) == " " do i=i+1 end
          return i
        end
      end
    end
    i=i+1
  end
end
print(find("|| ok",2))"#,
  // A guarded call in the arm allocates above both compared locals.
  r#"local function pick(t, f, next_value)
  local x,y = 0,0
  while x < 8 do
    local a,b,s = next_value(x)
    local c,d,u = next_value(y)
    local l = math.max(a,b)
    local r = math.max(c,d)
    if l < r and not (x == a and y == b) then
      x = a
      y = b
      if s and f(s) then break end
    elseif x ~= c or y ~= d then
      x = c
      y = d
      if u and f(u) then break end
    else
      break
    end
  end
  return x,y
end
print(pick({}, tostring, function(x) return x+1, x+2, true end))"#,
  // Two closing jumps can share their level and still delimit a nested block.
  r#"local function example(t,flag)
  if flag then
    local x = t.x
    do
      local y = t.y
      t.f = function() return x+y end
    end
  end
  return t
end
print(example({x=1,y=4},true).f())"#,
  // An elseif arm captures locals in the callee and argument slots of the preceding test.
  r#"local function format(v, make)
  if v == nil then
    return "nil"
  elseif type(v) == "string" then
    return v
  elseif type(v) == "table" then
    local kind = make(v)
    local label = kind == 1 and "+" or "-"
    local function show() return label, kind end
    return show()
  end
end
print(format("text"))
print(format({}, function() return 1 end))"#,
  // Folding a guard call must leave the previous field update in place.
  r#"local function do_work(t, opts)
  if opts.x == nil then opts.x = 42 end
  if type(opts.print) ~= "function" then opts.print = function(x) print(x) end end
  local x, y = opts.x, t
  return function() return x,y end
end
print(do_work(1,{})())"#,
  // An arm can reuse a call's frame for a choice and a captured table.
  r#"local function select_item(p, q)
  if type(p) == "table" and p.key then
    local item = q[p.key]
    local f = type(item) == "function" and item or type(item) == "table" and item[1]
    if type(f) ~= "function" then print("bad") return end
    local args = {}
    if type(item) == "table" and item.args then args = item.args end
    return function() return f(args) end
  end
end
print(select_item({key="a"}, {a={function(t) return #t end, args={1,2}}})())"#,
  // The same pair of call results serves a nested arm before one slot is captured.
  r#"local function f(flag, text, read, set)
  if flag then
    local option = text or ""
    if option == "" then return end
    if text then
      local a, b = text:match("(.)(.)")
      if not a then return end
      option = b .. a
    end
    local callback, err = read(option)
    if not callback then print(err) return end
    set(function() return callback() end)
  end
end
f(true, "ab", function(x) return function() return x end end, function(cb) print(cb()) end)"#,
  // A captured index reuses an iteration flag above the next call's result.
  r#"local function run(t, read)
  local i = #t
  while i >= 1 do
    local first = math.min(i, 1)
    local batch = read(t)
    local done = false
    for j = #batch, 1, -1 do
      if batch[j] then done = true break end
    end
    if done then break end
    i = first - 1
  end
  local size = read(t)
  local items = {}
  local pos = i + 1
  local function next_item() return size[pos], items[pos] end
  return next_item()
end
print(run({true},function(t) return t end))"#,
  // A constructor reuses slots released at the preceding close.
  r#"local function make(t)
  do
    local x = t.x
    local y = t.y
    t.add = function() return x+y end
  end
  local info = {first = t.x}
  local convert = tostring
  t.show = function() return convert(info.first) end
end
local t = {x=1,y=4}
make(t)
print(t.add(),t.show())"#,
  // An unguarded block can close between two arms on the same exit path.
  r#"local function bind(t,outer,inner)
  if outer then
    local x = t.x
    if inner then
      local y = t.y
      t.one = function() return x+y end
      do
        local z = t.z
        if t.enabled then
          local w = t.w
          t.two = function() return w + z + x + y end
        end
      end
    end
  end
end
local t = {x=1, y=2, z=3, w=4, enabled=true}
bind(t,true,true)
print(t.one(), t.two())"#,
  // Successive global and field function assignments release their setup slots.
  r#"local function make(o)
  local original = original_fn
  original_fn = function(x) return original(x) end
  local next_fn = extra_fn
  extra_fn = function(x) return next_fn(x) end
  local get = api.get
  api.get = function() return get() + o end
  local set = api.set
  api.set = function(v) return set(v+o) end
end
original_fn, extra_fn = math.abs, tostring
api = {get=function() return 1 end, set=math.abs}
make(2)
print(api.get(),api.set(1),original_fn(-1),extra_fn(7))"#,
  // The target key first occurs in a record value after the first record name.
  r#"local function reset(t)
  local update = {before=t.log.value, ok=true}
  t.log = update
  return t
end
print(reset({log={value=7}}).log.before)"#,
  // A call can read the destination's key after resolving its callee.
  r#"local function reset(src)
  local dst = {}
  local result = math.abs(src.value)
  dst.value = result
  return dst
end
print(reset({value=-2}).value)"#,
  // The first operand of the fallback precedes both assignment keys.
  r#"local function store(src,t)
  local value = src.ok and src.info and tostring(src.info)
  t.item,t.ready = value or nil,true
end
local t = {}
store({ok=true,info=2},t)
print(t.item,t.ready)"#,
  // The next field update reuses all three method result slots.
  r#"local function split(s)
  local t={s=s,i=1}
  t.first,t.last,t.word = t.s:find("(%w+)",t.i)
  t.i = t.last+1
  return t.word,t.i
end
print(split("hello"))"#,
  // An arithmetic update to an iterator variable keeps its own register.
  r#"local function f(items)
  local sum=0
  for _,v in ipairs(items) do
    v=v/2
    sum=sum+v
  end
  return sum
end
print(f({2,6,4}))"#,
  // A copied accumulator stays below each succeeding operand frame.
  r#"local function sum(a,b)
  local x = a
  x = x + math.abs(b)
  x = x + math.abs(a)
  return x
end
print(sum(1,-4))"#,
  // A repeat overwrites the lower local before reading it on any iteration.
  r#"local function last(t)
  local prev,cur
  repeat
    prev = cur
    cur = table.remove(t)
  until cur == nil
  return prev
end
print(last({1,2,3}))"#,
  // Successive closures used as keys reserve separate slots.
  r#"local function assign(t)
  local function label() return "a" end
  t[label] = tostring(1)
  local function next_label() return "b" end
  t[next_label] = tostring(2)
  return t
end
local count=0
for _ in pairs(assign({})) do count=count+1 end
print(count)"#,
  // A recursive declaration can start above a stored function.
  r#"local function make(t)
  local function one(x) return x end
  t.one=one
  local function sum(x) if x==0 then return 0 end return x+sum(x-1) end
  t.sum=sum
end
local t={}
make(t)
print(t.one(2),t.sum(3))"#,
  // The alternate branch captures a slot used by the comparison.
  r#"local function pick()
  local t={}
  local f
  if _VERSION >= "Lua 5.3" then
    f=function() return t end
  else
    local str=tostring
    local function conv() return str(3) end
    f=function() return conv() end
  end
  return f
end
print(type(pick()()))"#,
  r#"-- Both paths join at the final test. Only a break reserves a CLOSE
-- after its jump on Lua 5.5.
local function plain(n, report)
  for i = 1, n do
    local keep = false
    if i == 2 then
      keep = true
    else
      report(keep)
      keep = true
    end
    if not keep then break end
  end
end
local function skip(n, report)
  for i = 1, n do
    local keep = false
    repeat
      if i == 2 then
        keep = true
        break
      end
      report(keep)
      keep = true
    until true
    if not keep then break end
  end
end
plain(3, print)
skip(3, print)"#,
  // Every path skips the final flag update in the one-pass repeat.
  r#"local function visit(items)
  for i,v in ipairs(items) do
    local again=false
    repeat
      do
        if v<0 then again=true break end
        if v==0 then print(i) break end
        print(v)
        break
      end
      again=true
    until true
    if not again then break end
  end
end
visit({-1,-2,3})"#,
  // An uninitialized field value can remain allocated after its last read.
  r#"local function api()
  local t={}
  local missing
  t.config=missing
  function t.make() return 2 end
  return t
end
print(api().make())"#,
  // A result copied below the call frame is updated in its destination.
  r#"local function last(s)
  local at=0
  local n=1
  while n>0 do
    at, ignored, ignored = s:find("(%w)")
    at=at-1
    break
  end
  return at
end
print(last(" abc"))"#,
  // A record field and the outer choice each have a short-circuit join.
  r#"local function pick(flag, send, text, mode)
  if flag then
    text = mode == "raw" and text or send(text, {kind = mode == "csv" and "text" or nil})
  elseif mode == nil then
    return "empty"
  end
  return text
end
print(pick(true, function(s, opts) return s .. opts.kind end, "ok", "csv"))"#,
  // The right operand of the comparison is itself a materialized comparison.
  r#"local function filtered(a, b, c, select)
  if a or b and select(c) ~= (c == 1) then return 3 end
  return 5
end
print(filtered(false, true, 0, function(n) return n > 0 end))"#,
  // The in-place choice rejoins at a break.
  r#"local function fill(t, value)
  for i = 1, #t do
    if t[i] then
      value = value or t[i]
      break
    end
  end
  return value
end
print(fill({false, 7}))"#,
  // A call can keep its own result while comparisons share a boolean tail.
  r#"local function blend(x, y, f)
  return x == y and f(x) and (function() return y > 0 end)()
    or (x < y or y < 8 and x < 4) and (f(x) and x <= f(y) or f(y) and y <= f(x))
end
print(blend(1, 2, function(n) return n + 1 end))"#,
  // The guard consumes a local whose slot stays reserved after the return.
  r#"local function previous(t, back, default)
  local size = #t - (back and 1 or 0)
  if size <= 0 then return default end
  local element = t[back and #t - 1 or #t]
  if not element then return -1 end
  return element
end
print(previous({3, 5}, true, 0))"#,
  // Both outcomes of a guard reach the last list operand.
  r#"local function parse(a, b)
  return {tonumber(a) or 0, (b == "" or b == "-") and nil or tonumber(b)}
end
local t = parse("3", "4")
print(t[1], t[2])"#,
  // A numeric literal must keep the explicit unary minus on its local.
  r#"local x = 0.0
x = -x
print(1 / x)"#,
  // The comparison is materialized below the call and its concatenation.
  r#"local function wrap(options, format)
  local wide = options.format ~= "single"
  local result = format("[" .. (wide and "many" or "one") .. "]")
  return result .. "!"
end
print(wrap({}, string.upper))"#,
  // A length assignment consumes a local below the next call.
  r#"local function measure(left, right, parse)
  local count = 0
  local first = parse(left .. right)
  count = #first
  left = parse(left .. right .. "!")
  return count, left
end
print(measure("ab", "cd", string.upper))"#,
  // SELF reserves the next frame before the arithmetic expression is folded.
  r#"local function offset(obj, total, scale)
  local step = obj:size() / scale
  local delta = math.ceil(step) - step
  total = total + delta
  local width = obj:size() - math.ceil(step)
  return width + total
end
print(offset({size = function() return 10 end}, 0, 4))"#,
  // The early exit of a repeat can be threaded past the enclosing else.
  r#"local function take(s)
  local token
  if s then
    repeat
      token = s:sub(1,1)
    until token == "" or ("yx"):find(token, 1, true)
  else
    token = "."
  end
  return token
end
print(take("x"))"#,
  // A compound break shares the first test with the while header.
  r#"local function consume(s, pos)
  local n = 0
  while true do
    local i = s:match("()%w", pos)
    local stop = s:match("%d+()", i) or s:match("%a+()", i)
    if not stop or (i > 1 and i == pos) then break end
    n = n + 1
    pos = stop
  end
  return n
end
print(consume("1a", 1))"#,
  // Each loop clears the final result of its own multi-assignment.
  r#"local function strip(s)
  while true do
    local n
    s, n = string.gsub(s, "^a", "")
    if n == 0 then break end
  end
  while true do
    local n
    s, n = string.gsub(s, "^b", "")
    if n == 0 then break end
  end
  return s
end
print(strip("aabbc"))"#,
  // The until condition reads a slot captured later by an independent closure.
  r#"local function index(t, target)
  local count = #t
  local i = 1
  repeat
    local item = t[i]
    i = i + 1
  until item == target or count < i
  if count < i then return nil end
  local result = {}
  return function() return result, i end
end
local found = index({1,2,3}, 1)
local _, n = found()
print(n)"#,
  // The two returns differ by the slots reserved for the iteration.
  // The local belongs to the condition in the first loop and to a
  // separate repeat block in the second.
  r#"local function guarded(src, ...)
  local n = 0
  while true do
    local v = src.item
    n = n + 1
    if not v or n == 2 then return ... end
  end
end
local function separate(src, ...)
  local n = 0
  while true do
    repeat
      local v = src.item
      n = n + 1
    until not v or n == 2
    return ...
  end
end
print(guarded({item=true}, 4, nil, false))
print(separate({}, 4, nil, false))"#,
  // An early break separates two loops that share a header.
  r#"local function read(next_item, emit)
  local item
  local n = 0
  while true do
    while true do
      item = next_item()
      if item then break end
      n = n + 1
      emit(n)
      if n > 5 then error("exhausted") end
    end
    if item == 1 then break end
    n = n + 1
  end
  return n
end
print(read(function() return 1 end, print))"#,
  // A later closure in the entry sequence captures a higher forward declaration.
  r#"local a, b, c, d
a = function(x) return x * 2 end
b = function(x) return d(a(x)) end
c = function(x) return d(x) end
d = function(x) return x - 1 end
print(b(4), c(5))"#,
  // The last forward declaration is filled by a closure and returned directly.
  r#"local step = 3
local a, b, c
a = function(x) return x + step end
b = function(x) return x - 1 end
c = function(x) return a(b(x)) end
return c"#,
  // A branch moves a fresh closure into a lower local.
  r#"local chosen, spare
if select('#', ...) == 0 then
  local function triple(n) return n * 3 end
  chosen = triple
else
  chosen = function(n) return spare or n end
end
print(chosen(5))"#,
  // A recursive function takes the slot of the previous loop's local.
  r#"local function scan(values)
  local i = 1
  while values[i] do
    local result = tonumber(values[i])
    if result then return result end
    i = i + 1
  end
  local function count(n)
    if n == 0 then return 0 end
    return 1 + count(n - 1)
  end
  return count(i)
end
print(scan({"a", "b"}))"#,
  // Both tested locals stay in scope through the repeat condition.
  r#"local function walk(queue)
  local found
  repeat
    found = false
    local size = #queue
    local last = 0
    for i = 1, #queue do
      last = i
      if queue[i] then found = true break end
    end
  until found or last == size
  return found
end
print(walk({false, true}))"#,
  // A missing lookup is filled before the next expression allocates a table.
  r#"local function collect(values, key)
  local a = values.one[key]
  if not a then
    a = 10
    values.one[key] = a
  end
  values.two = values.two or {}
  return values.one[key]
end
print(collect({one = {}}, "x"))"#,
  // The compiler visits upvalue receivers before clearing the fields in reverse.
  r#"local first, second, third = {}, {}, {}
local function clear(key)
  first[key], second[key], third[key] = nil, nil, nil
end
clear(2)
print(first[2], third[2])"#,
  // The next assignment still allocates above the last table receiver.
  r#"local items, current, stamp = {{}, {}}, 2, 17
local function annotate()
  repeat
    local node = items[current]
    node.id = stamp
    current = current - 1
  until current == 0
end
annotate()
print(items[1].id)"#,
  // Captured iteration and branch locals close at different levels.
  r#"local function visit(values)
  local found = {}
  for _, key in ipairs(values) do
    local i = key + 1
    if not found[i] then
      local total = 2
      found[i] = function() return total + i end
    end
  end
  return found[2]()
end
print(visit({1,2,1}))"#,
  // The first flag test precedes a second literal write to the same slot.
  r#"local loaded = false
if loaded then return end
loaded = true
local base = math.abs
print(base(-4))"#,
  // The short-circuit operands can share a path to the same boolean load.
  r#"local function pick(v, opts)
  local result = v == 1 and (opts.short and "ok" or true) or false
  return result
end
print(pick(1, {short=true}))"#,
  // A constant false operand can have its own jump before the else arm.
  r#"local function project(v, calc)
  local x
  if calc(v) == 4 or false then
    x = 7
  else
    x = calc(-v)
  end
  return x
end
print(project(-4, math.abs))"#,
  // The guard and increment share the local used as the table key.
  r#"local t, extra = {}, 7
local function add(i)
  local d = i or 0
  if d > 10 then return end
  d = d + 1
  t[d] = extra
end
add(2)
print(t[3])"#,
  // Both comparisons branch to one loop exit. The second materializes a boolean.
  r#"local function scan(flags, start, last)
  local yes = flags[start] == true
  local i = start + 1
  while i < last and (flags[i] == true) == yes do
    i = i + 1
  end
  return i
end
local flags = {true, true, false, false, true}
print(scan(flags,1,6), scan(flags,3,6), scan(flags,5,6))"#,
  // The store after the guard still allocates its receiver above the call result.
  r#"local cache={}
local function set(k,v,validate)
  local value = v or k
  local ok = pcall(validate, value)
  if not ok then value = nil end
  cache[k] = value
  return value
end
print(set("x", 1, function() end),set("y", nil, error))"#,
  // The iterator starts above the tested local even after a write to a lower slot.
  r#"local function select_index(t, get, ref)
  local pos = ref.i
  local line = get(t, pos)[1]
  if line ~= ref.value then
    pos = nil
    for i, value in ipairs(t) do
      if value == ref.value then pos = i end
    end
  end
  return pos
end
local function get(t, i) return {t[i]} end
print(select_index({5,6},get,{i=1,value=6}))"#,
  // The next closure still allocates above the table used for the first store.
  r#"local f = {}
local m = {}
function m.foo() end
function f.read() return f end
print(f.read() == f)"#,
  // The alternatives share a single return. Preserve short-circuit evaluation.
  r#"local function apply(skip, record, now)
  local found = record()
  if skip or found and now() - (found.start or 0) < 3 then return end
  print("applied")
end
local function read() return {start=2} end
apply(true,read,error)
apply(false,read,function() return 5 end)"#,
  // Equal return values can also come from separate instructions.
  r#"local function select_value(a, b, c)
  if a then return "same" end
  if b then
    if c then return "same" end
  end
  return "rest"
end
print(select_value(true), select_value(false,true,true), select_value(false,true,false))"#,
  // A guarded call keeps its result below the callback in the nested else arm.
  r#"local pending = {}
local function open_all(names,open,close)
  local count = 0
  for _,name in ipairs(names) do
    local h = open()
    local t = {h=h}
    local code = h and h:start(name, function(v) t.x = v end)
    if code == 0 then
      pending[name] = t
      count = count + 1
    elseif h then
      close(h)
    end
  end
  return count
end
local function open() return { start = function(self, name, done) done(name) return 0 end } end
print(open_all({"test"},open,error))"#,
];
