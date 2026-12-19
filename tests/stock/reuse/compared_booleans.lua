-- The comparison needs the value of its operand. The write only
-- occurs when the surrounding guard actually reaches it.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold(n)
  local value = {}
  held[n] = value
  return value
end
local function spill()
  local a, b, c, d = hold(1), hold(2), hold(3), hold(4)
end
local function compare(spill, src, enabled, report, ...)
  spill()
  local result
  if (not enabled) == true then result = "off" else result = "on" end
  return src.last, result
end
local function choose(spill, src, enabled, report, ...)
  spill()
  if (not (enabled or src.x)) == true then report(1) end
  return src.last
end
local function joined(spill, src, enabled, report, ...)
  spill()
  local result
  if (not (enabled and ...)) == true then result = 1 else result = 2 end
  return src.last, result
end
-- The first NOT in a double negation can overwrite a temporary
-- above an existing local before the second lookup.
local function convert(spill, src, enabled, report, ...)
  spill()
  local result = src.x
  result = enabled and true or false
  return not result or src.last
end
-- Assigning to an existing local can use the following register as a
-- temporary. A callback after the assignment can still see its contents.
local function double(spill, src, enabled, report, ...)
  spill()
  local value = src.x
  value = not not value
  return src.last, value
end
local function pair(spill, src, enabled, report, ...)
  spill()
  local value = src.x
  value = value and 1 or 2
  return src.last, value
end
local function both(spill, src, enabled, report, ...)
  spill()
  local value = src.x
  value = enabled and value and true or false
  return src.last, value
end
local function either(spill, src, enabled, report, ...)
  spill()
  local value = src.x
  value = (enabled or src.x) and true or false
  return src.last, value
end
local function negative(spill, src, enabled, report, ...)
  spill()
  local value = src.x
  value = (not (enabled or src.x) or false) and enabled
  return src.last, value
end
local function negate(spill, src, enabled, report, ...)
  spill()
  local value = src.x
  value = not not (value and src.q)
  return src.last, value
end
local function literal(spill, src, enabled, report, ...)
  spill()
  local value = src.x
  value = (enabled or false) and nil
  return not value and src.last
end
-- A boolean guard can branch to a literal without allocating
-- a temporary above saved before the second lookup.
local function selected(spill, src, enabled, report, ...)
  spill()
  local saved = src.x
  return (not enabled or not src.x) and false and report(enabled)
end
-- Both comparisons read two temporary operands. Only the second
-- function needs the old value to stay bound during the comparison.
local function fresh(spill, src, enabled, report, ...)
  spill()
  local match = src.x ~= nil and src.x == src.q
  return src.last, match
end
local function update(spill, src, enabled, report, ...)
  spill()
  local match = src.x
  match = match ~= nil and src.x == src.q
  return src.last, match
end
local function skipped(spill, src, enabled, report, ...)
  spill()
  local unused = (not enabled or false) and 2
  return src.last
end
-- Losing the conditional copy can keep the old value in the table
-- alive even though the local has no further reads.
local function clear(spill, src, enabled, report, ...)
  spill()
  local value = src.x
  value = enabled and value and not src.q
  return src.last
end
local function alias(spill, src, enabled, report, ...)
  spill()
  local value = enabled
  value = (enabled and value) or (src.x == src.q)
  return src.last
end
local function empty(spill, src, enabled, report, ...)
  spill()
  local prior = src.x
  local unused = nil and 1
  return src.last
end
local function constant(spill, src, enabled, report, ...)
  spill()
  local unused = not nil or src.q
  return src.last
end
local function skip(spill, src, enabled, report, ...)
  spill()
  local unused
  if enabled or (not (enabled or src.x)) == true then end
  return src.last
end
local function unused(spill, src, enabled, report, ...)
  spill()
  local reserved
  if (not src.x) == true then end
  return src.last
end
-- The callee slot can be reused for a local in the branch.
local function checked(spill, src, enabled, report, ...)
  spill()
  if report(src.x) then
    local result
    result = report(enabled) or 1
    return result
  end
  return enabled
end
local function report(value)
  collectgarbage()
  print(held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil)
  return value
end
for _, flag in ipairs({ false, true }) do
  local src = setmetatable({}, { __index = function(_, key)
    collectgarbage()
    print(key, held[1] ~= nil, held[2] ~= nil, held[3] ~= nil, held[4] ~= nil, held[5] ~= nil)
    if key == "x" and flag then return hold(5) end
    return false
  end })
  print(checked(spill, src, flag, report, true))
  for _, run in ipairs({
    compare, choose, joined, convert, double, pair, both, either,
    negative, negate, literal, selected, fresh, update, skipped, clear, alias,
    empty, constant, skip, unused
  }) do
    print(run(spill, src, flag, print, true))
    print(run(spill, src, not flag, print, false))
  end
end

-- A comparison can reuse the test slot before loading the next operand.
local function ready(data)
  return data.reader and data.reader:open() and data.reader:size() == data.limit.bytes
end
local reader = {
  open = function() return true end,
  size = function() return 17 end
}
print(ready({ reader = reader, limit = { bytes = 17 } }))
-- The receiver of the fallback lookup can be loaded before its key.
local function select_label(item, labels)
  return function()
    local label = item.label or labels[item.id]
    return label, label
  end
end
print(select_label({ id = 3 }, { [3] = "three" })())
