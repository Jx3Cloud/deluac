---@mod java-tools.tools.concurrency.rules.futures CompletableFuture
---
---@brief [[
---Checks for CompletableFuture:
---
---  A stage whose result is dropped with no exceptionally, handle or whenComplete: when
---  the stage fails, nothing sees the exception.
---  get() or join() on another future inside a callback, which blocks the thread that
---  runs the callback. A future the chain is already waiting for is fine, so it is left
---  alone.
---  supplyAsync or runAsync without an executor in a Spring project: they use
---  ForkJoinPool.commonPool(), which Spring doesn't manage and which doesn't run on
---  virtual threads when spring.threads.virtual.enabled is on.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')

local WARN, INFO = analysis.WARN, analysis.INFO

local M = {}

-- Stages that end a chain without handing the failure to anyone.
local STAGES = {
  thenApply = true,
  thenAccept = true,
  thenRun = true,
  thenCompose = true,
  thenCombine = true,
  thenApplyAsync = true,
  thenAcceptAsync = true,
  thenRunAsync = true,
  thenComposeAsync = true,
  supplyAsync = true,
  runAsync = true,
}

-- Calls that observe a failure or wait for the result.
local HANDLERS = {
  exceptionally = true,
  exceptionallyAsync = true,
  exceptionallyCompose = true,
  handle = true,
  handleAsync = true,
  whenComplete = true,
  whenCompleteAsync = true,
  join = true,
  get = true,
  getNow = true,
}

-- Calls whose lambda runs on a pool thread when a stage completes.
local CALLBACKS =
  vim.tbl_extend('force', STAGES, { handle = true, handleAsync = true, whenComplete = true, whenCompleteAsync = true })

local FUTURE_TYPES = { CompletableFuture = true, Future = true, CompletionStage = true }

local EXECUTOR_TYPES = { Executor = true, TaskExecutor = true, AsyncTaskExecutor = true, ExecutorService = true }

local KEYWORDS = {
  ['return'] = true,
  ['if'] = true,
  ['else'] = true,
  ['for'] = true,
  ['while'] = true,
  var = true,
  ['throw'] = true,
  ['try'] = true,
  yield = true,
}

---The `. name (` calls at the top level of tokens `first` to `last`, and whether an `=` assigns the result.
---@param f java-tools.concurrency.File
---@param first integer
---@param last integer
---@return { name: string, i: integer }[] calls, boolean assigned
local function chain(f, first, last)
  local calls, assigned = {}, false
  local k = first

  while k <= last do
    if (f:is(k, '(') or f:is(k, '{') or f:is(k, '[')) and f:pair(k) then
      k = f:pair(k)
    elseif f:is(k, '=') then
      assigned = true
    elseif f:is(k, '.') and f:name(k + 1) and f:is(k + 2, '(') then
      calls[#calls + 1] = { name = f:name(k + 1), i = k + 1 }
    end

    k = k + 1
  end

  return calls, assigned
end

---A name for the failure in a lambda that the file doesn't already use.
---@param f java-tools.concurrency.File
---@return string
local function failure_name(f)
  for _, name in ipairs { 'ex', 'error', 'failure', 'cause' } do
    if not f:names()[name] then
      return name
    end
  end

  return 'asyncFailure'
end

---How the file logs, when it does.
---@param f java-tools.concurrency.File
---@return boolean
local function has_slf4j_log(f)
  return f:names().log == true
    and (f.text:find('org.slf4j', 1, true) ~= nil or f.text:find('lombok.extern.slf4j', 1, true) ~= nil)
end

---@param f java-tools.concurrency.File
---@param out table[]
local function ignored_result(f, out)
  local seen = {}

  for i = 3, #f.toks do
    local name = f:name(i)

    if name and STAGES[name] and f:is(i - 1, '.') and f:is(i + 1, '(') then
      local first, last = f:stmt(i)

      if
        not seen[first]
        and f:is(last, ';')
        and f:name(first)
        and not KEYWORDS[f:name(first)]
        and (f:is(first + 1, '.') or f:is(first + 1, '('))
      then
        seen[first] = true
        local calls, assigned = chain(f, first, last - 1)
        local final = calls[#calls]
        local handled = false

        for _, c in ipairs(calls) do
          handled = handled or HANDLERS[c.name] == true
        end

        if final and not assigned and not handled and STAGES[final.name] and f:pair(final.i + 1) == last - 1 then
          local ex = failure_name(f)
          local handler = has_slf4j_log(f) and ('log.error("Async task failed", %s)'):format(ex)
            or ('%s.printStackTrace()'):format(ex)

          out[#out + 1] = f:problem(
            final.i,
            final.i,
            WARN,
            'future-ignored',
            (
              'The future from %s() is dropped with no exceptionally, handle or whenComplete, so a failure in the '
              .. 'chain is lost silently.'
            ):format(final.name),
            {
              title = 'Report failures with exceptionally',
              edits = {
                {
                  s = f.toks[last].s,
                  e = f.toks[last].s,
                  text = ('.exceptionally(%s -> { %s; return null; })'):format(ex, handler),
                },
              },
            }
          )
        end
      end
    end
  end
end

---Whether the name occurs in the statement outside tokens `from` to `to`.
---@param f java-tools.concurrency.File
---@param name string
---@param first integer
---@param last integer
---@param from integer
---@param to integer
---@return boolean
local function used_outside(f, name, first, last, from, to)
  for k = first, last do
    if (k < from or k > to) and f:name(k) == name then
      return true
    end
  end

  return false
end

---@param f java-tools.concurrency.File
---@param out table[]
local function blocking_callback(f, out)
  local types = f:types()

  for i = 3, #f.toks do
    local name = f:name(i)

    if name and CALLBACKS[name] and f:is(i - 1, '.') and f:is(i + 1, '(') and f:pair(i + 1) then
      local open, close = i + 1, f:pair(i + 1)
      local first, last = f:stmt(i)

      for k = open + 1, close - 3 do
        local receiver = f:name(k)
        local call = f:is(k + 1, '.') and (f:is(k + 2, 'join') or f:is(k + 2, 'get')) and f:seq(k + 3, '(', ')')

        if
          call
          and receiver
          and not f:is(k - 1, '.')
          and FUTURE_TYPES[types[receiver] or '']
          and not used_outside(f, receiver, first, last, open, close)
        then
          out[#out + 1] = f:problem(
            k,
            k + 2,
            WARN,
            'future-blocking-callback',
            (
              '%s.%s() blocks the thread that runs this %s callback. Combine the futures with thenCompose or '
              .. 'thenCombine instead.'
            ):format(receiver, f:name(k + 2), name)
          )
        end
      end
    end
  end
end

---An executor field of the type around token `i`, when exactly one fits.
---@param f java-tools.concurrency.File
---@param i integer
---@return string|nil
local function executor_field(f, i)
  local method, ty = f:method_of(i)

  if not method or method.modifiers.static then
    return nil
  end

  local found

  for _, field in ipairs(ty.fields) do
    if EXECUTOR_TYPES[field.type:match('^[%w_]+')] and not field.modifiers.static then
      if found then
        return nil
      end

      found = field.name
    end
  end

  return found
end

---@param f java-tools.concurrency.File
---@param out table[]
local function common_pool(f, out)
  if not f.project.uses.spring_boot and not f.text:find('org.springframework', 1, true) then
    return
  end

  for i = 3, #f.toks do
    local name = f:name(i)

    if
      (name == 'supplyAsync' or name == 'runAsync')
      and f:seq(i - 2, 'CompletableFuture', '.')
      and f:is(i + 1, '(')
      and f:pair(i + 1)
    then
      if #f:args(i + 1) == 1 then
        local field = executor_field(f, i)
        local close = f:pair(i + 1)

        out[#out + 1] = f:problem(
          i,
          i,
          INFO,
          'future-common-pool',
          (
            'CompletableFuture.%s() without an executor runs on ForkJoinPool.commonPool(). Spring does not manage '
            .. 'that pool, and it does not use virtual threads when spring.threads.virtual.enabled is on.'
          ):format(name),
          field
              and {
                title = ('Run on %s'):format(field),
                edits = { { s = f.toks[close].s, e = f.toks[close].s, text = ', ' .. field } },
              }
            or nil
        )
      end
    end
  end
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}
  local names = f:names()

  if not names.CompletableFuture and not names.thenApply and not names.thenAccept then
    return out
  end

  ignored_result(f, out)
  blocking_callback(f, out)
  common_pool(f, out)

  return out
end

return M
