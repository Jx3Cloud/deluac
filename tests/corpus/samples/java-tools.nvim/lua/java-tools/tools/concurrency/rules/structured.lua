---@mod java-tools.tools.concurrency.rules.structured structured concurrency and scoped values
---
---@brief [[
---Checks for StructuredTaskScope and ScopedValue, judged by the project's Java:
---
---  preview APIs without --enable-preview in the build. Structured concurrency is a
---  preview API from 21 to 27 and final in 28 (JEP 543). Scoped values are preview
---  from 21 to 24 and final in 25 (JEP 506).
---  the Java 25 shape, `open(Joiner)` and `Joiner`, used before 25 (JEP 505)
---  a subtask read before join(), a scope forked on but never joined, and fork() from
---  inside a subtask, which only the scope's owner thread may call
---  a scope that isn't closed by a try-with-resources
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local buildfile = require('java-tools.tools.concurrency.buildfile')
local facts = require('java-tools.tools.concurrency.facts')
local preview = require('java-tools.tools.concurrency.preview')
local scopes = require('java-tools.tools.concurrency.rules.scopes')

local ERROR, WARN = analysis.ERROR, analysis.WARN

local M = {}

---Whether the file can mean java.util.concurrent.StructuredTaskScope. Only a file that names
---the class is looked at, and the answer is kept for the other checks.
---@param f java-tools.concurrency.File
---@return boolean
local function imports_scope(f)
  if f.imports_scope == nil then
    f.imports_scope = f:names().StructuredTaskScope ~= nil
      and (
        f.text:find('java.util.concurrent.StructuredTaskScope', 1, true) ~= nil
        or f.text:find('import%s+java%.util%.concurrent%.%*') ~= nil
      )
  end

  return f.imports_scope
end

---The first token of a preview API the file uses, and which API it is. Imports and
---qualified names are skipped, a usage is what needs the flag.
---@param f java-tools.concurrency.File
---@return integer|nil, string|nil
local function preview_use(f)
  local structured = facts.needs_preview(facts.structured(f.major)) and imports_scope(f)
  local scoped = facts.needs_preview(facts.scoped_values(f.major))

  local first, api

  local function consider(name, accepts)
    for _, i in ipairs(f:positions(name)) do
      if first and i > first then
        return
      end

      if not f:is(i - 1, '.') and accepts(i) then
        first, api = i, name

        return
      end
    end
  end

  if structured then
    consider('StructuredTaskScope', function()
      return true
    end)
  end

  if scoped then
    consider('ScopedValue', function(i)
      return f:is(i + 1, '.') or f:is(i + 1, '<')
    end)
  end

  return first, api
end

---@param f java-tools.concurrency.File
---@param out table[]
local function missing_preview(f, out)
  if f.project.build == 'none' then
    return
  end

  local i, api = preview_use(f)

  if not i then
    return
  end

  local state = preview.state(f.project)
  local jep = api == 'ScopedValue' and 'JEP 506' or ('JEP %d'):format(facts.structured_jep(f.major))
  local fix = buildfile.fix(f.path, f.root)

  if not state.compile then
    out[#out + 1] = f:problem(
      i,
      i,
      ERROR,
      'preview-compile',
      ('%s is a preview API in Java %d (%s) and the build does not pass --enable-preview to the compiler.'):format(
        api,
        f.major,
        jep
      ),
      fix
    )
  elseif not state.run then
    out[#out + 1] = f:problem(
      i,
      i,
      WARN,
      'preview-run',
      (
        '%s is a preview API in Java %d (%s). The build compiles with --enable-preview, but tests and the app start '
        .. 'without it and fail with UnsupportedClassVersionError.'
      ):format(api, f.major, jep),
      fix
    )
  end
end

---`Joiner` and `open` came with Java 25.
---@param f java-tools.concurrency.File
---@param out table[]
local function new_api_too_early(f, out)
  if not f.major or f.major < 21 or facts.open_api(f.major) or not imports_scope(f) then
    return
  end

  for _, i in ipairs(f:positions('StructuredTaskScope')) do
    if f:is(i + 1, '.') and (f:is(i + 2, 'open') or f:is(i + 2, 'Joiner')) and not f:is(i - 1, '.') then
      out[#out + 1] = f:problem(
        i,
        i + 2,
        ERROR,
        'structured-api-too-new',
        (
          'StructuredTaskScope.%s arrived in Java 25 (JEP 505). Java %d scopes are subclasses: new '
          .. 'StructuredTaskScope.ShutdownOnFailure().'
        ):format(f:name(i + 2), f.major)
      )
    end
  end
end

---A subtask read before join(), and a scope that never joins.
---@param f java-tools.concurrency.File
---@param out table[]
local function join_order(f, out)
  for _, scope in ipairs(scopes.of(f)) do
    local forks = scopes.calls(scope, 'fork')
    local joins = vim.list_extend(scopes.calls(scope, 'join'), scopes.calls(scope, 'joinUntil'))
    local first_join = math.huge

    for _, j in ipairs(joins) do
      first_join = math.min(first_join, j.i)
    end

    if #forks > 0 and #joins == 0 and not scope.escapes then
      out[#out + 1] = f:problem(
        scope.name_i,
        scope.name_i,
        ERROR,
        'structured-no-join',
        (
          'The scope %s forks subtasks but never joins. close() then throws IllegalStateException, and the subtasks '
          .. 'never get their results read.'
        ):format(scope.name)
      )
    end

    for _, fork in ipairs(forks) do
      local s_first, s_last = f:stmt(fork.i)
      local var

      for k = s_first, fork.name_i - 1 do
        if f:is(k, '=') and f:name(k - 1) then
          var = f:name(k - 1)
        end
      end

      for k = s_last + 1, scope.body_close - 1 do
        if
          var
          and k < first_join
          and f:name(k) == var
          and f:is(k + 1, '.')
          and (f:is(k + 2, 'get') or f:is(k + 2, 'exception'))
          and not f:is(k - 1, '.')
        then
          out[#out + 1] = f:problem(
            k,
            k + 2,
            ERROR,
            'structured-read-before-join',
            (
              '%s.%s() runs before %s.join(). A subtask has no result until the owner joins, so this throws '
              .. 'IllegalStateException.'
            ):format(var, f:name(k + 2), scope.name)
          )
        end
      end
    end
  end
end

---Whether a scope variable is forked, joined or closed anywhere after token `from`.
---@param f java-tools.concurrency.File
---@param name string
---@param from integer
---@return boolean used, boolean closed
local function usage(f, name, from)
  local used, closed = false, false

  for k = from, #f.toks do
    if f:name(k) == name and f:is(k + 1, '.') then
      used = used or f:is(k + 2, 'fork') or f:is(k + 2, 'join')
      closed = closed or f:is(k + 2, 'close')
    elseif f:is(k, 'try') and f:is(k + 1, '(') and f:name(k + 2) == name and f:is(k + 3, ')') then
      closed = true
    end
  end

  return used, closed
end

---fork() on a scope from inside one of its own subtasks. Only the owner thread may
---fork, so the call fails at run time.
---@param f java-tools.concurrency.File
---@param out table[]
local function fork_in_subtask(f, out)
  for _, scope in ipairs(scopes.of(f)) do
    for _, fork in ipairs(scopes.calls(scope, 'fork')) do
      for _, open in ipairs(f:enclosing_parens(fork.i)) do
        local outer = f:name(open - 1) == 'fork' and f:name(open - 3) == scope.name and f:is(open - 2, '.')

        if outer and open > scope.body_open then
          out[#out + 1] = f:problem(
            fork.i,
            fork.i,
            ERROR,
            'structured-fork-in-subtask',
            (
              '%s.fork() runs inside a subtask of %s. Only the thread that opened a scope can fork in it: open a '
              .. 'nested scope in the subtask instead.'
            ):format(scope.name, scope.name)
          )
          break
        end
      end
    end
  end
end

---A scope declared as a local that no try-with-resources closes.
---@param f java-tools.concurrency.File
---@param out table[]
local function unclosed(f, out)
  if not f:names().StructuredTaskScope then
    return
  end

  for eq = 2, #f.toks do
    local name = f:is(eq, '=') and f:name(eq - 1)
    local creates = f:seq(eq + 1, 'new', 'StructuredTaskScope') or f:seq(eq + 1, 'StructuredTaskScope', '.', 'open')

    if name and creates and not f:in_resources(eq) then
      local used, closed = usage(f, name, eq)

      if used and not closed then
        out[#out + 1] = f:problem(
          eq - 1,
          eq - 1,
          ERROR,
          'structured-unclosed',
          (
            'The scope %s is never closed. Open it in a try-with-resources so close() waits for the subtasks and '
            .. 'the scope ends where it began.'
          ):format(name)
        )
      end
    end
  end
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not f.major or f.major < 21 then
    return out
  end

  missing_preview(f, out)
  new_api_too_early(f, out)
  join_order(f, out)
  fork_in_subtask(f, out)
  unclosed(f, out)

  return out
end

return M
