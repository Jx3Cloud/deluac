---@mod java-tools.tools.logging.check.expensive arguments built for nothing
---
---@brief [[
---A `log.debug` or `log.trace` argument that does work, a call with arguments, a stream, a `new`,
---runs even when the level is off. With SLF4J 2 the fix is the fluent API, where the argument
---is a lambda that only runs when the event is logged:
---
---    log.atDebug().setMessage("Order {}").addArgument(() -> render(order)).log();
---
---Before SLF4J 2 the fix guards the statement with `isDebugEnabled()`. Getters, `size()`,
---`toString()` and the like are cheap enough, and a call already inside a guard is fine.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local calls = require('java-tools.tools.logging.check.calls')
local code = require('java-tools.tools.modern.code')
local lazy = require('java-tools.tools.logging.check.lazy')

local M = {}

local CHEAP = { size = true, length = true, name = true, id = true, toString = true, isEmpty = true, ordinal = true }

---Whether tokens `a` to `b` do more work than reading a value.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return boolean
local function costly(f, a, b)
  for k = a, b do
    local name = f:name(k)

    if f:is(k, 'new') then
      return true
    elseif name and f:is(k + 1, '(') and not f:is(k - 1, 'new') then
      local empty = f:is(k + 2, ')')

      if not empty or not (name:match('^get%u') or name:match('^is%u') or name:match('^has%u') or CHEAP[name]) then
        return true
      end
    end
  end

  return false
end

---Whether a call sits in an `if` that asks whether its level is on.
---@param f java-tools.concurrency.File
---@param call table
---@return boolean
local function guarded(f, call)
  local first = f:stmt(call.name)
  local k = first

  local function asks(close)
    local open = f:pair(close)

    return open and f:is(open - 1, 'if') and f:slice(open, close):find('Enabled', 1, true) ~= nil
  end

  if f:is(first - 1, ')') and asks(first - 1) then
    return true
  end

  while k do
    k = f:block_open(k)

    if k and f:is(k - 1, ')') and asks(k - 1) then
      return true
    end
  end

  return false
end

---The fluent call for a statement: message, arguments, the cause.
---@param f java-tools.concurrency.File
---@param call table
---@param flags boolean[] Which arguments are costly.
---@return string[]
local function fluent(f, call, flags)
  local level = call.level == 'debug' and 'atDebug' or 'atTrace'
  local lines = { ('%s.%s()'):format(f:slice(call.name, call.name), level) }
  local last = #call.args

  lines[#lines + 1] = ('.setMessage(%s)'):format(f:slice(call.args[1][1], call.args[1][2]))

  for i = 2, last do
    local a, b = call.args[i][1], call.args[i][2]
    local arg = f:slice(a, b)

    if i == last and i > 2 and calls.is_throwable(f, a, b) then
      lines[#lines + 1] = ('.setCause(%s)'):format(arg)
    else
      lines[#lines + 1] = ('.addArgument(%s)'):format(flags[i] and ('() -> ' .. arg) or arg)
    end
  end

  lines[#lines + 1] = '.log();'

  return lines
end

---The edit that rewrites the statement of a call with the fluent API.
---@param f java-tools.concurrency.File
---@param call table
---@param flags boolean[]
---@return table
local function fluent_edit(f, call, flags)
  local s, e = f.toks[call.name].s, f.toks[call.close + 1].e + 1
  local indent = code.indent(f, s)
  local unit = code.unit(indent)
  local lines = fluent(f, call, flags)
  local text = lines[1]

  for i = 2, #lines do
    text = text .. '\n' .. indent .. unit .. unit .. lines[i]
  end

  return { s = s, e = e, text = text }
end

---The edit that puts the statement of a call in an `isDebugEnabled()` guard.
---@param f java-tools.concurrency.File
---@param call table
---@return table
local function guard_edit(f, call)
  local s, e = f.toks[call.name].s, f.toks[call.close + 1].e + 1
  local indent = code.indent(f, s)
  local unit = code.unit(indent)
  local check = call.level == 'debug' and 'isDebugEnabled' or 'isTraceEnabled'
  local body = code.reindent(f.text:sub(s, e - 1), unit)
  local text = ('if (%s.%s()) {\n%s%s%s\n%s}'):format(f:slice(call.name, call.name), check, indent, unit, body, indent)

  return { s = s, e = e, text = text }
end

---@param f java-tools.concurrency.File
---@param call table
---@param flags boolean[]
---@return table|nil
local function fix_of(f, call, flags)
  local statement = f:is(call.name - 1, ';') or f:is(call.name - 1, '{') or f:is(call.name - 1, '}')

  if not (statement and f:is(call.close + 1, ';') and calls.plain(f, call.name, call.close)) then
    return nil
  end

  local literal = f.toks[call.args[1][1]].t == 'string' and call.args[1][1] == call.args[1][2]

  if f.facts.fluent and literal then
    local title = 'Use the fluent API, which builds arguments only when the level is on'

    return lazy.fix({ title = title, bulk = false }, function()
      return { fluent_edit(f, call, flags) }
    end)
  elseif f.facts.fluent then
    return nil
  end

  local check = call.level == 'debug' and 'isDebugEnabled' or 'isTraceEnabled'

  return lazy.fix({ title = 'Guard with ' .. check .. '()', bulk = false }, function()
    return { guard_edit(f, call) }
  end)
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not f.facts.has_slf4j then
    return out
  end

  local maybe_guard = f.text:find('Enabled', 1, true)

  for _, call in ipairs(calls.of(f)) do
    local first = call.args[calls.message_index(f, call)]
    local flags, any = {}, false

    if
      (call.level == 'debug' or call.level == 'trace')
      and first
      and first[1] == first[2]
      and f.toks[first[1]].t == 'string'
    then
      for i = 2, #call.args do
        flags[i] = costly(f, call.args[i][1], call.args[i][2])
        any = any or flags[i]
      end
    end

    if any and not (maybe_guard and guarded(f, call)) then
      local fix = calls.message_index(f, call) == 1 and fix_of(f, call, flags) or nil

      out[#out + 1] = f:problem(
        call.name,
        call.close,
        analysis.HINT,
        'logging.expensive',
        'The arguments are computed even when ' .. call.level .. ' is off.',
        fix
      )
    end
  end

  return out
end

return M
