---@mod java-tools.tools.concurrency.facts what each Java release has
---
---@brief [[
---One table of the state of the concurrency APIs per Java major, so every rule and
---hover judges the project's Java the same way. Each fact names its JEP.
---
---  Virtual threads: preview in 19 (JEP 425) and 20 (JEP 436), final in 21 (JEP 444).
---  ExecutorService is AutoCloseable since 19 (JEP 425).
---  Pinning: synchronized pinned the carrier thread through 23. Java 24 lets a virtual
---  thread unmount while it waits for or holds a monitor (JEP 491). A native frame on
---  the stack still pins.
---  Structured concurrency: incubator in 19 (JEP 428) and 20 (JEP 437), preview in 21
---  (JEP 453), 22 (JEP 462), 23 (JEP 480), 24 (JEP 499), 25 (JEP 505), 26 (JEP 525)
---  and 27 (JEP 533), final in 28 (JEP 543). Through 24 a scope is a subclass,
---  `new StructuredTaskScope.ShutdownOnFailure()`. Java 25 replaced the subclasses
---  with `StructuredTaskScope.open(Joiner)` and removed ShutdownOnFailure,
---  ShutdownOnSuccess and joinUntil (JEP 505). Java 27 makes the throwing joiners
---  fail with ExecutionException instead of FailedException (JEP 533).
---  Java 26 renames anySuccessfulResultOrThrow to anySuccessfulOrThrow and makes
---  allSuccessfulOrThrow return a List (JEP 525). Java 27 gives StructuredTaskScope and
---  Joiner a third type parameter for the exception join() throws, and removes
---  FailedException and TimeoutException: open() and the throwing joiners throw
---  ExecutionException, a checked exception (JEP 533).
---  Checked against the real APIs of Temurin 26.0.2, Temurin 27.0.1 and the 28 early-access
---  build 26 (javap and javac). That 28 build compiles StructuredTaskScope without
---  --enable-preview, so it is final there (JEP 543), but 28 is early-access information.
---  Scoped values: preview in 21 (JEP 446), 22 (JEP 464), 23 (JEP 481) and 24
---  (JEP 487), final in 25 (JEP 506). Nothing changed in 26 or 27.
---@brief ]]

local M = {}

local JEP = 'https://openjdk.org/jeps/'

---@param n integer
---@return string
function M.jep_link(n)
  return ('[JEP %d](%s%d)'):format(n, JEP, n)
end

---@alias java-tools.concurrency.State 'none'|'incubator'|'preview'|'final'

---State of virtual threads on `major`.
---@param major integer|nil
---@return java-tools.concurrency.State
function M.virtual_threads(major)
  if not major or major < 19 then
    return 'none'
  end

  return major >= 21 and 'final' or 'preview'
end

---State of structured concurrency on `major`.
---@param major integer|nil
---@return java-tools.concurrency.State
function M.structured(major)
  if not major or major < 19 then
    return 'none'
  elseif major < 21 then
    return 'incubator'
  end

  return major >= 28 and 'final' or 'preview'
end

---The JEP that introduced the structured concurrency API of `major`.
---@param major integer
---@return integer
function M.structured_jep(major)
  local jeps = { [21] = 453, [22] = 462, [23] = 480, [24] = 499, [25] = 505, [26] = 525, [27] = 533 }
  return major >= 28 and 543 or jeps[major]
end

---Whether scopes are opened with `StructuredTaskScope.open(...)`, as in Java 25 and later.
---@param major integer|nil
---@return boolean
function M.open_api(major)
  return major ~= nil and major >= 25
end

---State of scoped values on `major`.
---@param major integer|nil
---@return java-tools.concurrency.State
function M.scoped_values(major)
  if not major or major < 20 then
    return 'none'
  elseif major < 21 then
    return 'incubator'
  end

  return major >= 25 and 'final' or 'preview'
end

---Whether `synchronized` pins a virtual thread's carrier while it blocks.
---@param major integer|nil
---@return boolean
function M.pins_on_synchronized(major)
  return major ~= nil and major >= 21 and major < 24
end

---Name of the Joiner factory that returns the first result: renamed in Java 26 (JEP 525).
---@param major integer|nil
---@return string
function M.any_joiner(major)
  return major and major >= 26 and 'anySuccessfulOrThrow' or 'anySuccessfulResultOrThrow'
end

---Whether the throwing joiners fail with ExecutionException.
---@param major integer|nil
---@return boolean
function M.joiner_execution_exception(major)
  return major ~= nil and major >= 27
end

---Whether the API a feature is in needs `--enable-preview` on `major`.
---@param state java-tools.concurrency.State
---@return boolean
function M.needs_preview(state)
  return state == 'preview'
end

---Name of the state, for messages.
---@param state java-tools.concurrency.State
---@return string
function M.label(state)
  return ({ none = 'not available', incubator = 'incubating', preview = 'a preview API', final = 'final' })[state]
end

return M
