---@mod java-tools.tools.jvm.dumps class histograms and heap dumps
---
---@brief [[
---A sorted top 50 of the classes that hold the most memory, and heap dumps to
---`<project>/.java-tools/dumps/`. A dump pauses the app and the file is about the size of the
---heap, so the heap size is shown and confirmed first.
---
---`tools.jvm.hprof_viewer` is a command, like `'mat'` or `{ 'visualvm', '--openfile' }`, that
---gets the file as its last argument. Unset, the file is only named.
---@brief ]]

local async = require('java-tools.core.async')
local commands = require('java-tools.tools.jvm.commands')
local heap = require('java-tools.tools.jvm.heap')
local histogram = require('java-tools.tools.jvm.histogram')
local jvms = require('java-tools.core.jvms')
local target = require('java-tools.tools.jvm.target')
local util = require('java-tools.core.util')

local M = {}

function M.histogram()
  async.run(function()
    local t = target.pick('JVM to take the class histogram of')

    if not t then
      return
    end

    local out, err = jvms.run(commands.histogram(t.jcmd, t.pid))
    local parsed = out and histogram.parse(out)

    if not parsed then
      util.error(err or "jcmd's class histogram had no classes in it")
      return
    end

    vim.schedule(function()
      util.scratch('java-tools://histogram', histogram.lines(parsed, t.pid))
    end)
  end)
end

---What the heap holds: `GC.heap_info` from Java 9, else the largest size its flags allow.
---@param t java-tools.jvm.Target
---@return string
local function heap_size(t)
  local out = jvms.run(commands.heap_info(t.jcmd, t.pid))
  local info = out and heap.parse_info(out)
  local max

  if not info then
    local flags = jvms.run(commands.vm_flags(t.jcmd, t.pid))
    max = flags and heap.max_from_flags(flags)
  end

  return heap.describe(info, max)
end

---Opens a heap dump with the viewer of the config, or says where the file is.
---@param file string
function M.open_file(file)
  local viewer = require('java-tools.config.internal').tool('jvm').hprof_viewer
  local cmd = type(viewer) == 'table' and vim.deepcopy(viewer) or require('java-tools.tools.run.configs').words(viewer)

  if #cmd == 0 then
    util.notify('The heap dump is at ' .. file)
    return
  end

  if vim.fn.executable(cmd[1]) ~= 1 then
    util.warn(("%s isn't installed, so the heap dump is only at %s"):format(cmd[1], file))
    return
  end

  table.insert(cmd, file)

  if not pcall(vim.system, cmd, { detach = true }) then
    util.warn(("Couldn't start %s. The heap dump is at %s"):format(cmd[1], file))
  end
end

function M.heap_dump()
  async.run(function()
    local t = target.pick('JVM to dump the heap of')

    if not t then
      return
    end

    local question = ('%s A dump pauses pid %d and the file is about that big. Dump it?'):format(heap_size(t), t.pid)

    if not require('java-tools.core.ui').confirm(question) then
      return
    end

    local file = commands.artifact(t.root, 'dumps', 'hprof')
    vim.fn.mkdir(vim.fs.dirname(file), 'p')
    util.notify(('Dumping the heap of pid %d. It stays paused until this is done.'):format(t.pid))

    local out, err = jvms.run(commands.heap_dump(t.jcmd, t.pid, file))

    if not out then
      util.error(err or 'jcmd could not dump the heap')
      return
    end

    vim.schedule(function()
      M.open_file(file)
    end)
  end)
end

---Opens a heap dump of the project, picked when `file` isn't given.
---@param file? string
function M.open(file)
  async.run(function()
    local root = require('java-tools.core.project').root_of(0)

    file = file
      or require('java-tools.core.ui').pick_one(target.files(root, 'dumps', 'hprof'), 'Heap dump', vim.fs.basename)

    if not file then
      util.notify('No heap dumps yet. :Java jvm heap_dump makes one.')
      return
    end

    vim.schedule(function()
      M.open_file(file)
    end)
  end)
end

return M
