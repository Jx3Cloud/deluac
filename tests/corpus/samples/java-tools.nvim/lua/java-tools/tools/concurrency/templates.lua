---@mod java-tools.tools.concurrency.templates live templates for concurrent code
---
---@brief [[
---Templates for the live template machinery of the templates tool, written for the
---project's Java so what they insert compiles there:
---
---  scope     a structured concurrency scope with two subtasks: `open()` and `join()` on
---            Java 25 and later, ShutdownOnFailure and throwIfFailed() on 21 to 24
---  vtexec    a virtual-thread-per-task executor in a try-with-resources
---  scopedv   ScopedValue.where(...).run(...)
---  cfall     two CompletableFutures joined with allOf
---
---Structured concurrency and, before Java 25, scoped values are preview APIs: the
---fix for a missing `--enable-preview` is offered once the code is in.
---@brief ]]

local facts = require('java-tools.tools.concurrency.facts')

local M = {}

---@param env java-tools.templates.Env
---@return string|nil, string[]|nil
local function scope(env)
  if not facts.structured(env.java) or facts.structured(env.java) == 'none' then
    return nil
  end

  local snippet

  if facts.open_api(env.java) then
    snippet = 'try (var ${1:scope} = StructuredTaskScope.open()) {\n'
      .. '\tvar ${2:first} = $1.fork(() -> ${3:firstTask()});\n'
      .. '\tvar ${4:second} = $1.fork(() -> ${5:secondTask()});\n'
      .. '\t$1.join();\n'
      .. '\t$0\n'
      .. '}'
  else
    snippet = 'try (var ${1:scope} = new StructuredTaskScope.ShutdownOnFailure()) {\n'
      .. '\tvar ${2:first} = $1.fork(() -> ${3:firstTask()});\n'
      .. '\tvar ${4:second} = $1.fork(() -> ${5:secondTask()});\n'
      .. '\t$1.join().throwIfFailed();\n'
      .. '\t$0\n'
      .. '}'
  end

  return snippet, { 'java.util.concurrent.StructuredTaskScope' }
end

---@param env java-tools.templates.Env
---@return string|nil, string[]|nil
local function executor(env)
  if facts.virtual_threads(env.java) ~= 'final' then
    return nil
  end

  return 'try (var ${1:executor} = Executors.newVirtualThreadPerTaskExecutor()) {\n\t$0\n}',
    { 'java.util.concurrent.Executors' }
end

---@param env java-tools.templates.Env
---@return string|nil
local function scoped(env)
  local state = facts.scoped_values(env.java)

  if state ~= 'final' and state ~= 'preview' then
    return nil
  end

  return 'ScopedValue.where(${1:KEY}, ${2:value}).run(() -> {\n\t$0\n});'
end

---@return string, string[]
local function fan_out()
  return 'var ${1:first} = CompletableFuture.supplyAsync(() -> ${2:firstTask()});\n'
    .. 'var ${3:second} = CompletableFuture.supplyAsync(() -> ${4:secondTask()});\n'
    .. 'CompletableFuture.allOf($1, $3).join();\n'
    .. 'var ${5:firstResult} = $1.join();\n'
    .. 'var ${6:secondResult} = $3.join();\n'
    .. '$0',
    { 'java.util.concurrent.CompletableFuture' }
end

---@type java-tools.templates.Template[]
M.LIST = {
  { prefix = 'scope', where = 'statement', desc = 'Structured concurrency scope with two subtasks', body = scope },
  {
    prefix = 'vtexec',
    where = 'statement',
    desc = 'Virtual thread per task executor in try-with-resources',
    body = executor,
  },
  { prefix = 'scopedv', where = 'statement', desc = 'ScopedValue.where(...).run(...)', body = scoped },
  { prefix = 'cfall', where = 'statement', desc = 'Two CompletableFutures joined with allOf', body = fan_out },
}

return M
