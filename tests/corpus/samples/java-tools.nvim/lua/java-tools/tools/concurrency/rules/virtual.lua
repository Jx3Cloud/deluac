---@mod java-tools.tools.concurrency.rules.virtual virtual threads and executors
---
---@brief [[
---Checks that depend on the project's Java:
---
---  synchronized around a blocking call on Java 21 to 23, where it pins the carrier
---  thread. Java 24 fixed that (JEP 491). It only matters when the project runs virtual
---  threads, so the rule waits for a sign of them.
---  A static initializer that blocks, which pins on every release, and a ThreadLocal
---  that caches an object per virtual thread.
---  A Semaphore that is acquired and never released.
---  A ThreadLocal that is set and removed around a call, where a ScopedValue fits: final
---  in Java 25 (JEP 506), a preview API from 21 to 24.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local facts = require('java-tools.tools.concurrency.facts')

local WARN, INFO, HINT = analysis.WARN, analysis.INFO, analysis.HINT

local M = {}

-- JDBC calls that wait for the database.
local JDBC = { executeQuery = true, executeUpdate = true, getConnection = true }

---Whether the file or the project shows virtual threads in use.
---@param f java-tools.concurrency.File
---@return boolean
function M.uses_virtual(f)
  local names = f:names()

  if names.ofVirtual or names.startVirtualThread or names.newVirtualThreadPerTaskExecutor then
    return true
  end

  return require('java-tools.tools.concurrency.settings').read(f.root).enabled
end

---Whether token `k` is the name of a call that blocks: sleep, or a JDBC call.
---@param f java-tools.concurrency.File
---@param k integer
---@return boolean
local function blocks(f, k)
  local name = f:name(k)

  if not name or not f:is(k - 1, '.') or not f:is(k + 1, '(') then
    return false
  end

  if name == 'sleep' then
    return f:is(k - 2, 'Thread') or f:is(k - 4, 'TimeUnit')
  end

  return JDBC[name] == true
end

---The first blocking call between tokens `first` and `last`.
---@param f java-tools.concurrency.File
---@param first integer
---@param last integer
---@return integer|nil
local function blocking_call(f, first, last)
  for k = first, last do
    if blocks(f, k) then
      return k
    end
  end
end

---@param f java-tools.concurrency.File
---@param i integer first token of the synchronized block or method
---@param first integer
---@param last integer
---@param out table[]
local function report_pinning(f, i, first, last, out)
  local call = blocking_call(f, first, last)

  if call then
    out[#out + 1] = f:problem(
      i,
      i,
      WARN,
      'virtual-pinning',
      (
        '%s() blocks inside synchronized, which pins the carrier thread of a virtual thread on Java %d. Java 24 '
        .. 'fixes it (JEP 491). Until then use a ReentrantLock.'
      ):format(f:name(call), f.major)
    )
  end
end

---@param f java-tools.concurrency.File
---@param out table[]
local function pinning(f, out)
  if not facts.pins_on_synchronized(f.major) or not M.uses_virtual(f) then
    return
  end

  for _, i in ipairs(f:positions('synchronized')) do
    if f:is(i + 1, '(') and f:pair(i + 1) and f:is(f:pair(i + 1) + 1, '{') then
      local open = f:pair(i + 1) + 1
      report_pinning(f, i, open, f:pair(open), out)
    elseif not f:is(i + 1, '(') then
      local open
      for k = i + 1, math.min(i + 40, #f.toks) do
        if f:is(k, '{') then
          open = k
          break
        elseif f:is(k, ';') then
          break
        end
      end

      if open and f:pair(open) then
        report_pinning(f, i, open, f:pair(open), out)
      end
    end
  end
end

---A static initializer that blocks. JEP 491 unpins `synchronized`, but a virtual thread
---that blocks in a class initializer, like one in a native frame, still pins its carrier.
---@param f java-tools.concurrency.File
---@param out table[]
local function initializer_pinning(f, out)
  if not f.major or f.major < 21 or not M.uses_virtual(f) then
    return
  end

  for _, i in ipairs(f:positions('static')) do
    if f:seq(i, 'static', '{') and f:pair(i + 1) then
      local call = blocking_call(f, i + 1, f:pair(i + 1))

      if call then
        out[#out + 1] = f:problem(
          i,
          i,
          INFO,
          'virtual-initializer-pinning',
          (
            '%s() blocks in a static initializer. Blocking while a class initializes still pins a virtual thread on '
            .. 'every Java release, JEP 491 included.'
          ):format(f:name(call))
        )
      end
    end
  end
end

---A ThreadLocal that caches an object per thread, when the project runs virtual threads.
---@param f java-tools.concurrency.File
---@param out table[]
local function threadlocal_cache(f, out)
  if not f.major or f.major < 21 or not f:names().withInitial or not M.uses_virtual(f) then
    return
  end

  for _, with in ipairs(f:positions('withInitial')) do
    local i = with - 2

    if f:seq(i, 'ThreadLocal', '.', 'withInitial', '(') then
      out[#out + 1] = f:problem(
        i,
        i + 2,
        HINT,
        'threadlocal-cache',
        'ThreadLocal.withInitial gives every thread its own copy. With virtual threads that means one per task, so an '
          .. 'expensive object costs memory and setup each time. Share a thread-safe instance, or pool it. '
          .. '-Djdk.traceVirtualThreadLocals shows where virtual threads use ThreadLocals.'
      )
    end
  end
end

---A Semaphore that is acquired in a file that never releases it.
---@param f java-tools.concurrency.File
---@param out table[]
local function semaphore_release(f, out)
  if not f:names().Semaphore then
    return
  end

  for name, ty in pairs(f:types()) do
    if ty == 'Semaphore' then
      local acquire, released

      for _, k in ipairs(f:positions(name)) do
        if f:is(k + 1, '.') and not f:is(k - 1, '.') then
          local method = f:name(k + 2) or ''
          acquire = acquire or (method:match('^acquire') or method:match('^tryAcquire')) and k
          released = released or method == 'release'
        end
      end

      if acquire and not released then
        out[#out + 1] = f:problem(
          acquire,
          acquire + 2,
          WARN,
          'semaphore-no-release',
          (
            '%s is acquired but never released in this file, so it runs out of permits and every later task waits '
            .. 'forever. Release in a finally block.'
          ):format(name)
        )
      end
    end
  end
end

---A static ThreadLocal field that is set and removed around work, where a ScopedValue fits.
---@param f java-tools.concurrency.File
---@param out table[]
local function thread_local(f, out)
  local state = facts.scoped_values(f.major)

  if state ~= 'final' and state ~= 'preview' then
    return
  end

  for _, i in ipairs(f:positions('static')) do
    if f:seq(i, 'static', 'final', 'ThreadLocal', '<') then
      local close = f:generic_end(i + 3)
      local name = close and f:name(close + 1)

      if name and f:is(close + 2, '=') and f:seq(close + 3, 'new', 'ThreadLocal') then
        local sets, removes = false, false

        for _, k in ipairs(f:positions(name)) do
          if f:is(k + 1, '.') then
            sets = sets or f:is(k + 2, 'set')
            removes = removes or f:is(k + 2, 'remove')
          end
        end

        if sets and removes then
          local when = state == 'final' and 'final in Java 25 (JEP 506)'
            or ('a preview API in Java %d, so it needs --enable-preview (JEP 446)'):format(f.major)

          out[#out + 1] = f:problem(
            close + 1,
            close + 1,
            HINT,
            'threadlocal-scoped-value',
            (
              '%s is set and removed around a call. A ScopedValue binds a value for exactly that call, is '
              .. 'immutable, and virtual and structured subtasks inherit it. ScopedValue is %s.'
            ):format(name, when)
          )
        end
      end
    end
  end
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not f.major or f.major < 19 then
    return out
  end

  pinning(f, out)
  initializer_pinning(f, out)
  thread_local(f, out)
  threadlocal_cache(f, out)
  semaphore_release(f, out)

  return out
end

return M
