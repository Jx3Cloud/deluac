---@mod java-tools.tools.concurrency.docs hover text for the concurrency APIs
---
---@brief [[
---What each API does on the project's Java, whether it is preview or final there, and
---the JEP, so hover answers the question the project actually has. The state of each API
---comes from |java-tools.tools.concurrency.facts|.
---@brief ]]

local facts = require('java-tools.tools.concurrency.facts')

local M = {}

local link = facts.jep_link

---A line saying where the API stands on `major`.
---@param state java-tools.concurrency.State
---@param major integer|nil
---@param jep string
---@param flag? boolean mention --enable-preview
---@return string
local function status(state, major, jep, flag)
  local java = major and ('Java %d'):format(major) or 'this project'

  if state == 'none' then
    return ('**Not available** on %s. %s'):format(java, jep)
  elseif state == 'incubator' then
    return ('**Incubating** on %s, in the `jdk.incubator.concurrent` module. %s'):format(java, jep)
  elseif state == 'preview' then
    return ('**Preview API** on %s%s. %s'):format(java, flag and ': compile and run with `--enable-preview`' or '', jep)
  end

  return ('**Final** on %s. %s'):format(java, jep)
end

---@param major integer|nil
---@return string
local function structured_jep(major)
  if major and major >= 21 then
    return ('Introduced by %s, current in %s.'):format(link(453), link(facts.structured_jep(major)))
  end

  return link(453)
end

-- Each entry: a title, and a function from the Java major to the markdown body.
M.ENTRIES = {
  StructuredTaskScope = {
    title = 'StructuredTaskScope',
    body = function(major)
      local open = 'Open a scope with `StructuredTaskScope.open()` or `open(Joiner)`, `fork` subtasks, and `join()` '
        .. 'to wait. The scope is `AutoCloseable`: close it with try-with-resources, so no subtask outlives the block.'
      local shape = facts.open_api(major) and open
        or 'Use a subclass: `new StructuredTaskScope.ShutdownOnFailure()` or `ShutdownOnSuccess<T>()`, `fork` '
          .. 'subtasks, then `join()`. Java 25 replaces the subclasses with `open(Joiner)` ([JEP '
          .. '505](https://openjdk.org/jeps/505)).'

      return status(facts.structured(major), major, structured_jep(major), true) .. '\n\n' .. shape
    end,
  },
  Joiner = {
    title = 'StructuredTaskScope.Joiner',
    body = function(major)
      if not facts.open_api(major) then
        return status('none', major, link(505)) .. '\n\nJoiner arrived in Java 25.'
      end

      local failure = facts.joiner_execution_exception(major)
          and '`ExecutionException`, a checked exception that join() declares'
        or '`FailedException`'

      return status(facts.structured(major), major, link(facts.structured_jep(major)), true)
        .. '\n\nA Joiner decides when a scope is done and what `join()` returns: `awaitAllSuccessfulOrThrow()`, '
        .. '`allSuccessfulOrThrow()`, `'
        .. facts.any_joiner(major)
        .. '()`, `awaitAll()`, `allUntil(predicate)`. The throwing joiners fail with '
        .. failure
        .. '.'
    end,
  },
  Subtask = {
    title = 'StructuredTaskScope.Subtask',
    body = function(major)
      return status(facts.structured(major), major, structured_jep(major), true)
        .. '\n\n`fork` returns a Subtask. Its `get()` and `exception()` throw `IllegalStateException` until the owner '
        .. 'has called `join()`.'
    end,
  },
  ShutdownOnFailure = {
    title = 'StructuredTaskScope.ShutdownOnFailure',
    body = function(major)
      if facts.open_api(major) then
        return '**Removed** in Java 25 ([JEP 505](https://openjdk.org/jeps/505)). Use `StructuredTaskScope.open()`: '
          .. 'its default joiner waits for all subtasks and cancels the rest when one fails.'
      end

      return status(facts.structured(major), major, structured_jep(major), true)
        .. '\n\nCancels the other subtasks when one fails. `join().throwIfFailed()` rethrows the first failure.'
    end,
  },
  ShutdownOnSuccess = {
    title = 'StructuredTaskScope.ShutdownOnSuccess',
    body = function(major)
      if facts.open_api(major) then
        return (
          '**Removed** in Java 25 ([JEP 505](https://openjdk.org/jeps/505)). Use `StructuredTaskScope.open(Joiner.'
          .. facts.any_joiner(major)
          .. '())`.'
        )
      end

      return status(facts.structured(major), major, structured_jep(major), true)
        .. '\n\nReturns the first subtask result and cancels the rest. `join().result()` reads it.'
    end,
  },
  ScopedValue = {
    title = 'ScopedValue',
    body = function(major)
      local jep = facts.scoped_values(major) == 'final' and link(506)
        or ('Preview since %s, current in %s.'):format(
          link(446),
          link(({ [21] = 446, [22] = 464, [23] = 481, [24] = 487 })[major or 0] or 446)
        )

      return status(facts.scoped_values(major), major, jep, true)
        .. '\n\nBinds a value for the duration of one call: `ScopedValue.where(KEY, value).run(() -> ...)`. The value '
        .. 'is immutable, read with `KEY.get()`, and subtasks forked in a `StructuredTaskScope` inherit it. Prefer it '
        .. 'to a `ThreadLocal` for per-request context, especially with virtual threads.'
    end,
  },
  newVirtualThreadPerTaskExecutor = {
    title = 'Executors.newVirtualThreadPerTaskExecutor',
    owner = 'Executors',
    body = function(major)
      return status(facts.virtual_threads(major), major, link(444))
        .. '\n\nStarts a new virtual thread for every task and never pools them. It is `AutoCloseable` since Java 19, '
        .. 'so use try-with-resources: `close()` waits for the tasks. Limit concurrency with a `Semaphore`, not a pool '
        .. 'size.'
    end,
  },
  ofVirtual = {
    title = 'Thread.ofVirtual',
    owner = 'Thread',
    body = function(major)
      return status(facts.virtual_threads(major), major, link(444))
        .. '\n\nA builder for virtual threads: `name(...)`, `start(runnable)`, `factory()`. Virtual threads are cheap, '
        .. 'so create one per task.'
    end,
  },
  startVirtualThread = {
    title = 'Thread.startVirtualThread',
    owner = 'Thread',
    body = function(major)
      return status(facts.virtual_threads(major), major, link(444))
        .. '\n\nStarts a virtual thread that runs the Runnable.'
    end,
  },
  Async = {
    title = '@Async',
    annotation = true,
    body = function(major)
      local virtual = '\n\nOn Java 21 with Spring Boot 3.2, `spring.threads.virtual.enabled=true` runs `@Async` '
        .. 'methods on virtual threads ([JEP 444](https://openjdk.org/jeps/444)).'
      local boot = major and major >= 21 and virtual or ''

      return 'Runs the method on a task executor. It needs `@EnableAsync`, a public method called through the Spring '
        .. 'proxy (not from its own class), and a `void` or `Future` return type.'
        .. boot
    end,
  },
}

---The hover markdown for the entry named `name`, on `major`.
---@param name string
---@param major integer|nil
---@return string|nil
function M.hover(name, major)
  local entry = M.ENTRIES[name]

  if not entry then
    return nil
  end

  return ('**%s**\n\n%s'):format(entry.title, entry.body(major))
end

return M
