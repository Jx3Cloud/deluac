---@mod java-tools.tools.concurrency.rules.migrate the structured concurrency API Java 25 replaced
---
---@brief [[
---Java 25 removed the StructuredTaskScope subclasses ShutdownOnFailure and
---ShutdownOnSuccess, and joinUntil, for `StructuredTaskScope.open(Joiner)` (JEP 505).
---The quick fix covers the common shape:
---
---  new StructuredTaskScope.ShutdownOnFailure()  becomes  StructuredTaskScope.open()
---  new StructuredTaskScope.ShutdownOnSuccess<T>()  becomes
---      StructuredTaskScope.open(StructuredTaskScope.Joiner.<T>anySuccessfulResultOrThrow())
---  scope.join().throwIfFailed() and scope.join().result()  become  scope.join()
---
---Java 26 renames anySuccessfulResultOrThrow to anySuccessfulOrThrow (JEP 525).
---
---It leaves a scope alone when it is used any other way or takes constructor arguments.
---Java 25 and 26 join() throws the unchecked FailedException, so a try with
---`catch (ExecutionException ...)` would no longer compile and gets no fix. Java 27
---join() throws ExecutionException, a checked exception, like throwIfFailed() and result()
---did (JEP 533): the fix needs one of those calls, so no new exception reaches the caller.
---A catch of the removed FailedException becomes ExecutionException on Java 27.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local facts = require('java-tools.tools.concurrency.facts')
local scopes = require('java-tools.tools.concurrency.rules.scopes')

local ERROR = analysis.ERROR

local M = {}

-- What each old scope kind may call for the fix to be safe.
local ALLOWED = {
  failure = { fork = true, join = true, throwIfFailed = true },
  success = { fork = true, join = true, result = true },
}

-- The call on a join() result that the new join() replaces.
local TERMINAL = { failure = 'throwIfFailed', success = 'result' }

---Whether a catch clause after the try body names ExecutionException.
---@param f java-tools.concurrency.File
---@param scope java-tools.concurrency.Scope
---@return boolean
local function catches_execution(f, scope)
  local k = scope.body_close + 1

  while f:is(k, 'catch') and f:is(k + 1, '(') and f:pair(k + 1) do
    for t = k + 2, f:pair(k + 1) do
      if f:name(t) == 'ExecutionException' then
        return true
      end
    end

    k = f:pair(k + 1) + 1
    k = (f:is(k, '{') and f:pair(k) or k - 1) + 1
  end

  return false
end

---An edit that deletes tokens `first` to `last`, and the whole line when they are alone on it.
---@param f java-tools.concurrency.File
---@param first integer
---@param last integer
---@return table
local function delete(f, first, last)
  local s, e = f.toks[first].s, f.toks[last].e + 1
  local line_start = f.text:sub(1, s - 1):match('.*\n()') or 1

  if f.text:sub(line_start, s - 1):match('^%s*$') and f.text:sub(e):match('^[ \t]*\n') then
    s, e = line_start, e + f.text:sub(e):match('^[ \t]*\n()') - 1
  end

  return { s = s, e = e, text = '' }
end

---Whether the scope already has a call that throws ExecutionException: throwIfFailed()
---or result(). On Java 27 join() throws it too, so only then is open() a drop-in.
---@param f java-tools.concurrency.File
---@param scope java-tools.concurrency.Scope
---@return boolean
local function has_terminal(f, scope)
  for k = scope.body_open + 1, scope.body_close - 1 do
    if f:name(k) == TERMINAL[scope.kind] and f:is(k - 1, '.') and f:is(k + 1, '(') then
      return true
    end
  end

  return false
end

---The edits that move one scope to the open() API, or nil when it isn't mechanical.
---@param f java-tools.concurrency.File
---@param scope java-tools.concurrency.Scope
---@return table[]|nil
local function migration(f, scope)
  local allowed = ALLOWED[scope.kind]
  local checked = facts.joiner_execution_exception(f.major)

  if
    not allowed
    or not scope.no_args
    or scope.escapes
    or (checked and not has_terminal(f, scope))
    or (not checked and catches_execution(f, scope))
  then
    return nil
  end

  local edits = {}

  for _, call in ipairs(scope.calls) do
    if not allowed[call.method] then
      return nil
    end

    local open = call.i + 1

    if call.method == 'join' then
      local terminal = f:seq(f:pair(open) + 1, '.', TERMINAL[scope.kind], '(', ')')

      if f:pair(open) ~= open + 1 then
        return nil
      elseif terminal then
        edits[#edits + 1] = delete(f, f:pair(open) + 1, f:pair(open) + 4)
      end
    elseif call.method == TERMINAL[scope.kind] then
      local chained = f:seq(call.i - 4, 'join', '(', ')', '.')

      if
        f:pair(open) ~= open + 1
        or (scope.kind == 'success' and not chained)
        or (not chained and not f:is(f:pair(open) + 1, ';'))
      then
        return nil
      elseif not chained then
        edits[#edits + 1] = delete(f, call.name_i, f:pair(open) + 1)
      end
    end
  end

  local creation = 'StructuredTaskScope.open()'

  if scope.kind == 'success' then
    local nested = scope.init_first + 3
    local type_arg = f:is(nested + 1, '<') and f:slice(nested + 2, f:generic_end(nested + 1) - 1) or ''
    type_arg = type_arg:gsub('%s+', '')
    creation = ('StructuredTaskScope.open(StructuredTaskScope.Joiner.%s%s())'):format(
      type_arg ~= '' and '<' .. type_arg .. '>' or '',
      facts.any_joiner(f.major)
    )
  end

  table.insert(edits, f:replace(scope.type_first, scope.init_last, ('var %s = %s'):format(scope.name, creation)))

  return edits
end

---@param f java-tools.concurrency.File
---@param out table[]
local function removed_api(f, out)
  if not facts.open_api(f.major) then
    return
  end

  for _, scope in ipairs(scopes.of(f)) do
    if scope.kind == 'failure' or scope.kind == 'success' then
      local nested = scope.init_first + 3
      local edits = migration(f, scope)
      local joiner = scope.kind == 'failure' and 'open()' or ('open(Joiner.%s())'):format(facts.any_joiner(f.major))

      out[#out + 1] = f:problem(
        nested,
        nested,
        ERROR,
        'structured-removed-api',
        ('StructuredTaskScope.%s was removed in Java 25 (JEP 505). Use StructuredTaskScope.%s.'):format(
          f:name(nested),
          joiner
        ),
        edits and { title = ('Use StructuredTaskScope.%s'):format(joiner), edits = edits } or nil
      )
    end

    for _, call in ipairs(scopes.calls(scope, 'joinUntil')) do
      out[#out + 1] = f:problem(
        call.i,
        call.i,
        ERROR,
        'structured-removed-api',
        'joinUntil was removed in Java 25. Open the scope with a timeout: StructuredTaskScope.open(joiner, cf -> '
          .. 'cf.withTimeout(duration)).'
      )
    end
  end
end

---The scope whose catch clauses start at token `k`, when a default open() scope.
---@param f java-tools.concurrency.File
---@param k integer token of the `catch` keyword
---@return boolean
local function after_default_scope(f, k)
  for _, scope in ipairs(scopes.of(f)) do
    local catch = scope.body_close + 1

    while f:is(catch, 'catch') and f:pair(catch + 1) do
      if catch == k then
        return scope.kind == 'open' and scope.no_args
      end

      local body = f:pair(catch + 1) + 1
      catch = (f:is(body, '{') and f:pair(body) or body - 1) + 1
    end
  end

  return false
end

---FailedException is gone in Java 27: join() throws ExecutionException (JEP 533).
---@param f java-tools.concurrency.File
---@param out table[]
local function failed_exception(f, out)
  if not facts.joiner_execution_exception(f.major) then
    return
  end

  for i = 3, #f.toks do
    if f:is(i, 'FailedException') and f:seq(i - 2, 'StructuredTaskScope', '.') then
      local catch = f:is(i - 3, '(') and f:is(i - 4, 'catch') and i - 4
      local fix

      if catch and f:name(i + 1) and after_default_scope(f, catch) then
        local edits = vim.tbl_map(function(e)
          return { raw = e }
        end, require('java-tools.java.imports').edits(f.lines, { 'java.util.concurrent.ExecutionException' }))
        table.insert(edits, 1, f:replace(i - 2, i, 'ExecutionException'))
        fix = { title = 'Catch ExecutionException', edits = edits }
      end

      out[#out + 1] = f:problem(
        i,
        i,
        ERROR,
        'structured-failed-exception',
        'FailedException was removed in Java 27: join() throws ExecutionException, with the subtask failure as its '
          .. 'cause (JEP 533).',
        fix
      )
    end
  end
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if f:names().StructuredTaskScope then
    removed_api(f, out)
    failed_exception(f, out)
  end

  return out
end

return M
