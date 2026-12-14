---@mod java-tools.tools.concurrency.rules.executors executors and thread pools
---
---@brief [[
---  A pool of virtual threads. Virtual threads are cheap, so they are created per task
---  (JEP 444, final in 21): newVirtualThreadPerTaskExecutor() or newThreadPerTaskExecutor.
---  An executor that is never shut down. ExecutorService has been AutoCloseable since
---  Java 19 (JEP 425), and close() waits for the tasks.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local facts = require('java-tools.tools.concurrency.facts')

local WARN = analysis.WARN

local M = {}

-- Pool factories that take a ThreadFactory, and the arguments they take with it.
local POOLS = { newFixedThreadPool = 2, newCachedThreadPool = 1 }

---`Thread.ofVirtual()...factory()` argument tokens, and whether more than the bare factory is set.
---@param f java-tools.concurrency.File
---@param range { [1]: integer, [2]: integer }
---@return boolean found, boolean bare
local function virtual_factory(f, range)
  if not f:seq(range[1], 'Thread', '.', 'ofVirtual', '(', ')') then
    return false, false
  end

  return true, range[2] - range[1] == 8 and f:seq(range[1] + 5, '.', 'factory', '(', ')')
end

---@param f java-tools.concurrency.File
---@param out table[]
local function virtual_pool(f, out)
  if facts.virtual_threads(f.major) ~= 'final' then
    return
  end

  for i = 1, #f.toks do
    local pool = f:is(i, 'Executors') and f:is(i + 1, '.') and POOLS[f:name(i + 2) or '']

    if pool and f:is(i + 3, '(') and f:pair(i + 3) then
      local args = f:args(i + 3)
      local factory = args[#args]
      local found, bare = false, false

      if #args == pool then
        found, bare = virtual_factory(f, factory)
      end

      if found then
        local replacement = bare and 'Executors.newVirtualThreadPerTaskExecutor()'
          or ('Executors.newThreadPerTaskExecutor(%s)'):format(f:slice(factory[1], factory[2]))

        out[#out + 1] = f:problem(
          i,
          f:pair(i + 3),
          WARN,
          'virtual-pool',
          'Do not pool virtual threads. They are cheap and meant to be created per task (JEP 444). To limit '
            .. 'concurrency, guard the work with a Semaphore.',
          {
            title = bare and 'Use newVirtualThreadPerTaskExecutor()'
              or 'Use newThreadPerTaskExecutor with the virtual factory',
            edits = { f:replace(i, f:pair(i + 3), replacement) },
          }
        )
      end
    end
  end
end

---The indentation of the line of token `i`, and one level of it, as the enclosing
---block's line differs from it.
---@param f java-tools.concurrency.File
---@param i integer
---@return string line_indent, string unit
local function indentation(f, i)
  local function indent_of(k)
    local line_start = f.text:sub(1, f.toks[k].s - 1):match('.*\n()') or 1
    return f.text:sub(line_start):match('^[ \t]*')
  end

  local indent = indent_of(i)
  local open = f:block_open(i)
  local outer = open and indent_of(open) or ''
  local unit = #indent > #outer and indent:sub(#outer + 1) or (indent:find('\t') and '\t' or '    ')

  return indent, unit
end

---The edits that wrap the statements after a declaration in a try-with-resources.
---@param f java-tools.concurrency.File
---@param decl_first integer first token of the declaration
---@param decl_last integer its `;`
---@param block_close integer the `}` that ends the enclosing block
---@return table[]|nil
local function wrap_in_try(f, decl_first, decl_last, block_close)
  for k = decl_last, block_close do
    if f.toks[k].t == 'text' then
      return nil
    end
  end

  local close_line = f.text:sub(1, f.toks[block_close].s - 1):match('.*\n()')

  if
    not close_line
    or close_line <= f.toks[decl_last].e
    or not f.text:sub(close_line, f.toks[block_close].s - 1):match('^%s*$')
  then
    return nil
  end

  local indent, unit = indentation(f, decl_first)
  local declaration = f:slice(decl_first, decl_last - 1)
  local body_start = f.toks[decl_last].e + 1
  local body_end = close_line
  local body = f.text:sub(body_start, body_end - 1)

  local lines = {}

  for line in (body .. '\n'):gmatch('(.-)\n') do
    lines[#lines + 1] = line:match('%S') and (unit .. line) or line
  end

  -- The text after the declaration starts on its own line, so drop the empty piece before the first break.
  local rest = table.concat(lines, '\n', 2, #lines - 1)

  return {
    {
      s = f.toks[decl_first].s,
      e = body_end,
      text = ('try (%s) {%s\n%s}\n'):format(declaration, #rest > 0 and '\n' .. rest or '', indent),
    },
  }
end

---Uses of an executor variable after its declaration: only calls on it, none that ends it.
---@param f java-tools.concurrency.File
---@param name string
---@param from integer
---@param to integer
---@return boolean
local function only_submits(f, name, from, to)
  for k = from, to do
    if f:name(k) == name and not f:is(k - 1, '.') then
      local method = f:is(k + 1, '.') and f:name(k + 2)

      if not method or method:match('^shutdown') or method == 'close' or method == 'awaitTermination' then
        return false
      end
    end
  end

  return true
end

---@param f java-tools.concurrency.File
---@param out table[]
local function unclosed_executor(f, out)
  if not f.major or f.major < 19 or not f:names().Executors then
    return
  end

  for i = 3, #f.toks do
    local name = f:is(i, '=') and f:name(i - 1)
    local ty = name and f:name(i - 2)
    local creates = f:seq(i + 1, 'Executors', '.')
      and (f:name(i + 3) or ''):match('^new')
      and f:is(i + 4, '(')
      and f:pair(i + 4)

    if
      creates
      and (ty == 'ExecutorService' or ty == 'ScheduledExecutorService' or ty == 'var')
      and not f:in_resources(i)
      and f:method_of(i)
    then
      local first, last = f:stmt(i)
      local open = f:block_open(first)
      local close = open and f:pair(open)

      if close and f:is(last, ';') and only_submits(f, name, last + 1, close) then
        local edits = wrap_in_try(f, first, last, close)

        out[#out + 1] = f:problem(
          i - 1,
          i - 1,
          WARN,
          'executor-unclosed',
          (
            'The executor %s is never shut down, so its threads outlive the method. ExecutorService is '
            .. 'AutoCloseable since Java 19: close() waits for the tasks, then shuts it down.'
          ):format(name),
          edits and { title = 'Close the executor with try-with-resources', edits = edits } or nil
        )
      end
    end
  end
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if f.major and f.major >= 19 then
    virtual_pool(f, out)
    unclosed_executor(f, out)
  end

  return out
end

return M
