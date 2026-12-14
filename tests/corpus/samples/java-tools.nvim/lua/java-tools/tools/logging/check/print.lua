---@mod java-tools.tools.logging.check.print output that skips the logger
---
---@brief [[
---`System.out.println`, `System.err.println`, `printf` and `e.printStackTrace()` in main code of a
---project with SLF4J. The fix logs through the class's logger at info, at error for stderr,
---adds the logger field when the class has none, or `@Slf4j` when the project uses Lombok and
---the file imports it. Test sources and the `main` method of a program are left alone.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local calls = require('java-tools.tools.logging.check.calls')
local field = require('java-tools.tools.logging.check.field')
local lazy = require('java-tools.tools.logging.check.lazy')
local message = require('java-tools.tools.logging.check.message')

local M = {}

local PRINTS = { println = true, print = true, printf = true, format = true }

---The template and arguments of what a print writes, or nil when they cannot be told.
---@param f java-tools.concurrency.File
---@param method string
---@param args table[]
---@return string|nil template, string[]|nil list
local function text_of(f, method, args)
  local first = args[1]

  if not first then
    return nil
  end

  local tokens = f.toks[first[1]]

  if method == 'printf' or method == 'format' then
    local list = {}

    for i = 2, #args do
      list[#list + 1] = f:slice(args[i][1], args[i][2])
    end

    local raw = first[1] == first[2] and tokens.t == 'string' and tokens.v:gsub('%%n$', ''):gsub('\\n$', '')

    return raw and message.convert_format(raw, #list), list
  elseif #args ~= 1 then
    return nil
  elseif first[1] == first[2] and tokens.t == 'string' then
    return tokens.v, {}
  end

  local parts = message.pieces(f, first[1], first[2])

  if #parts > 1 and f.toks[parts[1][1]].t == 'string' and parts[1][1] == parts[1][2] then
    local template, list = message.from_concat(f, parts)

    if template then
      return template, list
    end
  end

  return '{}', { f:slice(first[1], first[2]) }
end

---Whether a file is main code of a project that logs.
---@param f java-tools.concurrency.File
---@return boolean
local function applies(f)
  return f.facts.has_slf4j and not f.path:find('/src/test/', 1, true)
end

---@param f java-tools.concurrency.File
---@param k integer Token of the first word of the statement.
---@param close integer Token of its `)`.
---@param level string
---@param template string|nil
---@param list string[]|nil
---@param text string
---@return table
local function problem(f, k, close, level, template, list, text)
  local found = field.for_position(f, f.toks[k].s)
  local fix

  if found and template ~= nil and calls.plain(f, k, close) then
    local title = ('Log with %s.%s()'):format(found.name, level)

    fix = lazy.fix({ title = title, imports = found.imports, bulk = true }, function()
      local args = vim.list_extend({ '"' .. template .. '"' }, list or {})
      local call = ('%s.%s(%s)'):format(found.name, level, table.concat(args, ', '))

      return vim.list_extend({ { s = f.toks[k].s, e = f.toks[close].e + 1, text = call } }, found.edits)
    end)
  end

  return f:problem(k, close, analysis.INFO, 'logging.print', text, fix)
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not applies(f) or not (f.text:find('System.', 1, true) or f.text:find('printStackTrace', 1, true)) then
    return out
  end

  for k, t in ipairs(f.toks) do
    local statement = f:is(k - 1, ';') or f:is(k - 1, '{') or f:is(k - 1, '}')
    local method = t.t == 'ident' and not f:is(k - 1, '.') and (f:name(k + 2) or '')
    local stream = t.v == 'System' and (f:is(k + 2, 'out') or f:is(k + 2, 'err')) and f:name(k + 4)

    if statement and stream and f:is(k + 1, '.') and f:is(k + 3, '.') and PRINTS[stream] and f:is(k + 5, '(') then
      local close = f:pair(k + 5)
      local main = f:method_of(k)

      if close and f:is(close + 1, ';') and not (main and main.name == 'main') then
        local template, list = text_of(f, stream, f:args(k + 5))
        local level = f.toks[k + 2].v == 'err' and 'error' or 'info'

        local note = 'System.' .. f.toks[k + 2].v .. ' skips the logger.'

        out[#out + 1] = problem(f, k, close, level, template, list, note)
      end
    elseif statement and method == 'printStackTrace' and f:is(k + 1, '.') and f:is(k + 3, '(') and f:is(k + 4, ')') then
      out[#out + 1] =
        problem(f, k, k + 4, 'error', 'Unexpected error', { f.toks[k].v }, 'printStackTrace writes outside the log.')
    end
  end

  return out
end

return M
