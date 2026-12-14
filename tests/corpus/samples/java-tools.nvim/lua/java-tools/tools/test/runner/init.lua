---@mod java-tools.tools.test.runner running tests
---
---@brief [[
---Finds the tests to run with jdtls, asks it for the launch arguments, then starts
---the JVM directly and reads results from the runner's socket. Debugging goes
---through nvim-dap with the same arguments.
---@brief ]]

local async = require('java-tools.core.async')
local config = require('java-tools.config.internal')
local discover = require('java-tools.tools.test.runner.discover')
local finish = require('java-tools.tools.test.runner.finish').finish
local jdtls = require('java-tools.core.jdtls')
local jvm = require('java-tools.tools.test.runner.jvm')
local levels = require('java-tools.tools.test.runner.level')
local rerun = require('java-tools.tools.test.runner.rerun')
local report = require('java-tools.tools.test.runner.report')
local util = require('java-tools.core.util')

local M = {
  run_last = rerun.run_last,
  run_failed = rerun.run_failed,
  run_result = rerun.run_result,
  output_of = report.output_of,
  result_at_cursor = report.result_at_cursor,
  show_output = report.show_output,
  compare = report.compare,
}

---@class java-tools.test.Run
---@field scope string
---@field items table[] Test items picked to run.
---@field root string
---@field buf integer
---@field opts table
---@field parser java-tools.test.Parser|nil
---@field output string[]
---@field process vim.SystemObj|nil
---@field server uv.uv_tcp_t|nil
---@field started number
---@field finished boolean
---@field runner 'jdtls'|'build'

---@type java-tools.test.Run|nil
M.current = nil
---@type java-tools.test.Run|nil
M.last = nil

---Runs tests with Maven or Gradle and reads their XML reports.
---@param run java-tools.test.Run
---@param items table[]
local function run_build(run, items)
  require('java-tools.tools.test.build').run(run, items, finish)
end

---Runs tests of a scope from the current buffer.
---@param scope 'nearest'|'class'|'file'|'package'|'all'
---@param o? { debug?: boolean, coverage?: boolean }
function M.run(scope, o)
  o = o or {}
  local buf = vim.api.nvim_get_current_buf()

  if vim.bo[buf].filetype ~= 'java' then
    util.warn('Open a Java test file first')
    return
  end

  if M.current and not M.current.finished then
    M.stop()
  end

  vim.cmd('silent! wall')

  local client = jdtls.client(buf)

  if not client then
    util.warn('jdtls is not running')
    return
  end

  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local root = client.root_dir or jdtls.root(vim.api.nvim_buf_get_name(buf))

  async.run(function()
    local picked, level

    if scope == 'package' or scope == 'all' then
      local dir = vim.fs.dirname(vim.api.nvim_buf_get_name(buf))
      local files

      if scope == 'package' then
        files = require('java-tools.core.util').glob(dir, '*.java')
      else
        files = {}

        for _, d in ipairs(require('java-tools.core.project').source_dirs(root, 'test')) do
          vim.list_extend(files, util.find_files(d, '%.java$'))
        end
      end

      picked = {}

      for _, f in ipairs(files) do
        local items = discover.find_items(client, vim.uri_from_fname(f), buf) or {}
        local classes = discover.flatten(items)
        vim.list_extend(picked, classes)
      end

      level = levels.Class
    else
      local items = discover.find_items(client, vim.uri_from_bufnr(buf), buf)

      if not items then
        return
      end

      picked, level = discover.pick(items, scope, row)
    end

    if #picked == 0 then
      util.warn(jdtls.indexing(client) and 'No tests found yet: jdtls is still indexing' or 'No tests found here')
      return
    end

    M.start({ scope = scope, items = picked, level = level, root = root, buf = buf, opts = o }, client)
  end)
end

---Starts a run of resolved items. Must run inside async.run.
---@param spec { scope: string, items: table[], level: integer, root: string, buf: integer, opts: table }
---@param client vim.lsp.Client
function M.start(spec, client)
  if not require('java-tools.core.trust').permit(spec.root, 'Running tests') then
    return
  end

  ---@type java-tools.test.Run
  local run = vim.tbl_extend('force', spec, {
    output = {},
    started = vim.uv.hrtime(),
    finished = false,
    runner = config.tool('test').runner or 'jdtls',
  })

  M.current = run
  M.last = run

  local results = require('java-tools.tools.test.results')
  local names = {}

  for _, item in ipairs(spec.items) do
    local class, method = item.fullName:match('^(.-)#(.*)$')
    table.insert(names, class and results.key(class, method) or item.fullName)
  end

  results.reset(names)

  local label = #spec.items == 1 and spec.items[1].label or (#spec.items .. ' test classes')
  util.notify('Running ' .. label .. (spec.opts.debug and ' in the debugger' or ''))

  if run.runner == 'build' and not spec.opts.debug then
    run_build(run, spec.items)
    return
  end

  -- Tests run from target/classes, so changed sources and resources must be built first.
  if not jdtls.build(client) then
    run.finished = true
    return
  end

  local args = discover.launch_args(client, spec.items, spec.level, spec.buf)

  if not args then
    run.finished = true
    return
  end

  run.args = args

  if spec.opts.debug then
    jvm.debug(run, args, finish)
  else
    jvm.spawn(run, args, finish)
  end
end
function M.stop()
  local run = M.current

  if run and run.process and not run.finished then
    run.process:kill('sigterm')
    util.notify('Stopped the tests')
  end
end

return M
