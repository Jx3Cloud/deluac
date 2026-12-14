---@mod java-tools.tools.logging.check.message the message of a log call
---
---@brief [[
---Reads the message and arguments of an SLF4J call and finds what is wrong with them, and
---when it can say how to fix it, the rewritten call:
---
---  a message built with `+` or `String.format` becomes a `{}` template with the
---  pieces as arguments, so nothing is built when the level is off
---  an exception logged as `e.getMessage()`, `"..." + e` or into a `{}` becomes the last
---  argument, which is how SLF4J keeps the stack trace
---  a `{}` count that does not match the arguments is reported, the last exception not
---  counted, since SLF4J takes it as the cause
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local calls = require('java-tools.tools.logging.check.calls')
local lazy = require('java-tools.tools.logging.check.lazy')

local M = {}

local GETTERS = { getMessage = true, getLocalizedMessage = true, toString = true }

---Token ranges of the pieces of a `+` expression.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return { [1]: integer, [2]: integer }[]
local function pieces(f, a, b)
  local out, first, k = {}, a, a

  while k <= b do
    if (f:is(k, '(') or f:is(k, '[') or f:is(k, '{')) and f:pair(k) then
      k = f:pair(k)
    elseif f:is(k, '+') then
      out[#out + 1] = { first, k - 1 }
      first = k + 1
    end

    k = k + 1
  end

  out[#out + 1] = { first, b }

  return out
end

---The catch parameter that `e`, `e.getMessage()` or `e.toString()` at tokens `a` to `b` is about.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return string|nil name, boolean message Whether it was the text of the exception, not the exception.
local function caught(f, a, b)
  local name = f:name(a)

  if not name or not calls.is_caught(f, name, a) then
    return nil, false
  end

  if a == b then
    return name, false
  end

  if b == a + 4 and f:is(a + 1, '.') and GETTERS[f:name(a + 2) or ''] and f:is(a + 3, '(') and f:is(a + 4, ')') then
    return name, true
  end
end

---`%s` and `%d` of a format as `{}`, or nil when anything else is in it.
---@param raw string
---@param n integer Number of arguments.
---@return string|nil
local function placeholders_of(raw, n)
  if raw:find('{}', 1, true) or raw:find('%%[^sd]') or select(2, raw:gsub('%%[sd]', '')) ~= n then
    return nil
  end

  return (raw:gsub('%%[sd]', '{}'))
end

---The template of a message and its arguments from a `+` chain, the exception pulled out.
---@param f java-tools.concurrency.File
---@param parts { [1]: integer, [2]: integer }[]
---@return string|nil template, string[]|nil args, string|nil cause
local function from_concat(f, parts)
  local template, args, cause = {}, {}, nil

  for i, p in ipairs(parts) do
    local lit = p[1] == p[2] and f.toks[p[1]].t == 'string' and f.toks[p[1]].v

    if lit and lit:find('{}', 1, true) then
      return nil
    end

    local name = i == #parts and i > 1 and caught(f, p[1], p[2])

    if lit then
      template[#template + 1] = lit
    elseif name then
      cause = name
    else
      template[#template + 1] = '{}'
      args[#args + 1] = f:slice(p[1], p[2])
    end
  end

  local text = table.concat(template)

  if cause then
    text = text:gsub('[%s:%-]+$', '')
  end

  return text ~= '' and text or nil, args, cause
end

---The call rewritten around a template, its arguments and its cause.
---@param f java-tools.concurrency.File
---@param call table
---@param template string
---@param args string[]
---@param cause string|nil
---@return table edit
local function rebuild(f, call, template, args, cause)
  local index = calls.message_index(f, call)
  local out = {}

  for i = 1, index - 1 do
    out[#out + 1] = f:slice(call.args[i][1], call.args[i][2])
  end

  out[#out + 1] = '"' .. template .. '"'
  vim.list_extend(out, args)
  out[#out + 1] = cause

  return { s = f.toks[call.open + 1].s, e = f.toks[call.close].s, text = table.concat(out, ', ') }
end

---@param f java-tools.concurrency.File
---@param call table
---@param kind string
---@param message string
---@param edit? fun(): table Makes the edit of the fix, when there is a fix.
---@return table
local function problem(f, call, kind, message, edit)
  local severity = kind == 'logging.concat' and analysis.INFO or analysis.WARN
  local title = kind == 'logging.exception' and 'Pass the exception as the last argument' or 'Use {} placeholders'
  local fix = edit and lazy.fix({ title = title, bulk = true }, function()
    return { edit() }
  end)

  return f:problem(call.name, call.close, severity, kind, message, fix)
end

local CONCAT = 'The message is built even when the level is off. Use {} placeholders.'
local EXCEPTION = 'Pass the exception as the last argument, so the log keeps its stack trace.'

---@param f java-tools.concurrency.File
---@param p { [1]: integer, [2]: integer }
---@return boolean
local function is_literal(f, p)
  return p[1] == p[2] and f.toks[p[1]].t == 'string'
end

---Token ranges of the arguments after the message.
---@param call table
---@param index integer
---@return { [1]: integer, [2]: integer }[]
local function after(call, index)
  return vim.list_slice(call.args, index + 1)
end

---A message with `+` or `String.format` in it.
---@param f java-tools.concurrency.File
---@param call table
---@param a integer
---@param b integer
---@return table|nil
local function built(f, call, a, b)
  local clean = calls.plain(f, call.open, call.close)
  local extra = after(call, calls.message_index(f, call))
  local parts = pieces(f, a, b)

  if #parts > 1 and is_literal(f, parts[1]) then
    local tpl, args, cause = from_concat(f, parts)

    if #args == 0 and not cause and tpl then
      return nil
    end

    if tpl and not cause and #extra == 1 and calls.is_throwable(f, extra[1][1], extra[1][2]) then
      cause, extra = f:slice(extra[1][1], extra[1][2]), {}
    end

    local edit = clean and tpl and #extra == 0 and function()
      return rebuild(f, call, tpl, args, cause)
    end or nil

    return problem(f, call, cause and 'logging.exception' or 'logging.concat', cause and EXCEPTION or CONCAT, edit)
  end

  local fmt = f:seq(a, 'String', '.', 'format', '(') and f:pair(a + 3) == b and f:args(a + 3)

  if fmt and is_literal(f, fmt[1]) then
    local args = {}

    for i = 2, #fmt do
      args[#args + 1] = f:slice(fmt[i][1], fmt[i][2])
    end

    local tpl = placeholders_of(f.toks[fmt[1][1]].v, #args)
    local edit = clean and #extra == 0 and tpl and function()
      return rebuild(f, call, tpl, args, nil)
    end or nil

    return problem(f, call, 'logging.concat', 'Use {} placeholders, not String.format.', edit)
  end
end

---A literal template whose arguments are wrong or hide the exception.
---@param f java-tools.concurrency.File
---@param call table
---@param index integer
---@return table|nil
local function template(f, call, index)
  local token = f.toks[call.args[index][1]]
  local rest = after(call, index)
  local n, count = #rest, calls.placeholders(token.v)
  local last = rest[n]
  local name = last and caught(f, last[1], last[2])

  if name and count == n then
    local base = token.v:gsub('[%s:%-]*{}$', '')
    local args = {}

    for i = 1, n - 1 do
      args[#args + 1] = f:slice(rest[i][1], rest[i][2])
    end

    local fixable = base ~= token.v and base ~= '' and calls.plain(f, call.open, call.close)

    local edit = fixable and function()
      return rebuild(f, call, base, args, name)
    end or nil

    return problem(f, call, 'logging.exception', EXCEPTION, edit)
  end

  local throwable = last and calls.is_throwable(f, last[1], last[2])

  if count == n or throwable and count == n - 1 then
    return nil
  end

  for _, r in ipairs(rest) do
    if f:is(r[1], 'new') and f:is(r[1] + 2, '[') then
      return nil
    end
  end

  local message = 'The message has %d placeholder%s and the call %d argument%s.'

  local plural = { count == 1 and '' or 's', n == 1 and '' or 's' }

  return problem(f, call, 'logging.placeholders', message:format(count, plural[1], n, plural[2]))
end

---A call with the exception's message and no exception: `log.error(e.getMessage())`.
---@param f java-tools.concurrency.File
---@param call table
---@return table|nil
local function lone_message(f, call)
  local only = #call.args == 1 and call.args[1]
  local name, text = nil, false

  if only then
    name, text = caught(f, only[1], only[2])
  end

  if name and text then
    return problem(f, call, 'logging.exception', EXCEPTION, function()
      local at = f.toks[call.close].s

      return { s = at, e = at, text = ', ' .. name }
    end)
  end
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  for _, call in ipairs(calls.of(f)) do
    local index = calls.message_index(f, call)
    local arg = call.args[index]
    local found

    if arg and arg[1] == arg[2] and f.toks[arg[1]].t == 'string' then
      found = template(f, call, index)
    elseif arg then
      found = lone_message(f, call) or built(f, call, arg[1], arg[2])
    end

    out[#out + 1] = found or nil
  end

  return out
end

M.pieces, M.from_concat, M.convert_format = pieces, from_concat, placeholders_of

return M
