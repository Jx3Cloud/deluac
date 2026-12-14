---@mod java-tools.tools.concurrency.threads.render a thread dump as text
---
---@brief [[
---Turns the JSON of `jcmd <pid> Thread.dump_to_file -format=json` into lines. Threads
---sit in their container: the root, an executor, a ForkJoinPool or a structured
---concurrency scope, with nested containers under their parent. Virtual threads that
---have no name and the same state and stack are one line with a count, so ten thousand
---parked virtual threads stay readable. Stack frames are `at` lines that fold.
---@brief ]]

local M = {}

local MAX_TIDS = 6

---@class java-tools.concurrency.DumpThread
---@field tid string
---@field name string
---@field state? string
---@field virtual? boolean
---@field stack? string[]
---@field waitingOn? string

---@class java-tools.concurrency.Container
---@field container string
---@field parent? string
---@field owner? string
---@field threads java-tools.concurrency.DumpThread[]

---A readable name for a container, and whether it is a structured concurrency scope.
---@param container string
---@return string label, boolean scope
local function describe(container)
  local scope_name = container:match('^(.*)/jdk%.internal%.misc%.ThreadFlock')

  if container:find('ThreadFlock', 1, true) then
    return scope_name and scope_name ~= '' and ('scope ' .. scope_name) or 'scope', true
  end

  local pool = container:match('^(.-)/jdk%.internal%.vm%.SharedThreadContainer')

  if pool then
    return pool, false
  end

  return (container:gsub('^java%.util%.concurrent%.', '')), false
end

---Top frame as `Class.method`, from `module/pkg.Class.method(File.java:12)`.
---@param frame string
---@return string
local function short(frame)
  local call = frame:match('^[^/]*/(.*)$') or frame
  local qualified = call:match('^([^(]+)')

  return qualified:match('([%w_$]+%.[%w_$<>]+)$') or qualified
end

---Threads of a container grouped by what they do. Anonymous virtual threads with the
---same state and stack share a group.
---@param threads java-tools.concurrency.DumpThread[]
---@return { thread: java-tools.concurrency.DumpThread, tids: string[] }[]
local function groups(threads)
  local out, by_key = {}, {}

  for _, t in ipairs(threads) do
    local key = (t.virtual and (t.name or '') == '') and (t.state or '') .. '\0' .. table.concat(t.stack or {}, '\n')
      or nil
    local group = key and by_key[key]

    if group then
      table.insert(group.tids, t.tid)
    else
      group = { thread = t, tids = { t.tid } }
      out[#out + 1] = group

      if key then
        by_key[key] = group
      end
    end
  end

  return out
end

---@param group { thread: java-tools.concurrency.DumpThread, tids: string[] }
---@param indent string
---@param out string[]
local function thread_lines(group, indent, out)
  local t, n = group.thread, #group.tids
  local kind = t.virtual and 'virtual' or 'platform'
  local title

  if n > 1 then
    local shown = vim.list_slice(group.tids, 1, MAX_TIDS)
    title = ('%d %s threads  #%s%s'):format(n, kind, table.concat(shown, ' #'), n > MAX_TIDS and ' ...' or '')
  else
    title = ('%s  #%s  %s'):format(t.name ~= '' and t.name or '<unnamed ' .. kind .. '>', t.tid, kind)
  end

  local top = t.stack and t.stack[1] and ('  in ' .. short(t.stack[1])) or ''
  out[#out + 1] = ('%s%s  %s%s'):format(indent, title, t.state or '', top)

  if t.waitingOn then
    out[#out + 1] = ('%s    waiting on %s'):format(indent, t.waitingOn)
  end

  for _, frame in ipairs(t.stack or {}) do
    out[#out + 1] = ('%s    at %s'):format(indent, frame)
  end
end

---Counts of platform and virtual threads in the dump.
---@param containers java-tools.concurrency.Container[]
---@return integer platform, integer virtual
local function counts(containers)
  local platform, virtual = 0, 0

  for _, c in ipairs(containers) do
    for _, t in ipairs(c.threads or {}) do
      if t.virtual then
        virtual = virtual + 1
      else
        platform = platform + 1
      end
    end
  end

  return platform, virtual
end

---Lines for a decoded dump.
---@param dump table the `threadDump` object
---@return string[]
function M.lines(dump)
  local containers = dump.threadContainers or {}
  local platform, virtual = counts(containers)
  local out = {
    ('Thread dump of process %s, Java %s, %s'):format(
      dump.processId or '?',
      dump.runtimeVersion or '?',
      dump.time or ''
    ),
    ('%d threads: %d platform, %d virtual'):format(platform + virtual, platform, virtual),
    '',
  }

  local children = {}

  for _, c in ipairs(containers) do
    local parent = c.parent or ''
    children[parent] = children[parent] or {}
    table.insert(children[parent], c)
  end

  local owners = {}

  for _, c in ipairs(containers) do
    for _, t in ipairs(c.threads or {}) do
      owners[t.tid] = t.name ~= '' and t.name or ('#' .. t.tid)
    end
  end

  -- A container with no threads and nothing below it is noise.
  local function populated(c)
    if #(c.threads or {}) > 0 then
      return true
    end

    for _, child in ipairs(children[c.container] or {}) do
      if populated(child) then
        return true
      end
    end

    return false
  end

  local function walk(c, depth)
    if not populated(c) then
      return
    end

    local indent = ('  '):rep(depth)
    local label, scope = describe(c.container)
    local owner = scope and c.owner and (', owner ' .. (owners[c.owner] or '#' .. c.owner)) or ''

    out[#out + 1] = ('%s%s%s  (%d threads)'):format(indent, label, owner, #(c.threads or {}))

    for _, g in ipairs(groups(c.threads or {})) do
      thread_lines(g, indent .. '  ', out)
    end

    for _, child in ipairs(children[c.container] or {}) do
      walk(child, depth + 1)
    end
  end

  for _, root in ipairs(children[''] or {}) do
    walk(root, 0)
  end

  return out
end

---Fold level of a buffer line: stack frames fold, everything else stays open.
---@param lnum integer
---@return integer
function M.foldexpr(lnum)
  return vim.fn.getline(lnum):match('^%s+at ') and 1 or 0
end

---Text shown for a folded stack.
---@return string
function M.foldtext()
  return ('%s... %d frames'):format(vim.fn.getline(vim.v.foldstart):match('^%s*'), vim.v.foldend - vim.v.foldstart + 1)
end

return M
