---@mod java-tools.tools.test.runner.finish the end of a test run
---
---@brief [[
---Reads what the runner reported once a run is over: marks the results, publishes them,
---tells the user how many tests passed and fires `JavaToolsTestDone`.
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

---@param run java-tools.test.Run
function M.finish(run)
  if run.finished then
    return
  end

  run.finished = true

  if run.server then
    pcall(function()
      run.server:close()
    end)
  end

  local results = require('java-tools.tools.test.results')
  local parser = run.parser

  if not parser then
    return
  end

  parser:close()

  local tests = parser:tests()

  for _, r in ipairs(tests) do
    results.mark(r)
  end

  results.publish(tests, run.root, config.tool('test').open_quickfix == true)

  local passed, failed, skipped = 0, 0, 0

  for _, r in ipairs(tests) do
    if r.status == 'passed' then
      passed = passed + 1
    elseif r.status == 'failed' then
      failed = failed + 1
    elseif r.status == 'skipped' then
      skipped = skipped + 1
    end
  end

  run.summary = { passed = passed, failed = failed, skipped = skipped }

  local elapsed = (vim.uv.hrtime() - run.started) / 1e9
  local msg = ('Tests: %d passed, %d failed, %d skipped (%.1fs)'):format(passed, failed, skipped, elapsed)

  if #tests == 0 then
    msg = 'No test ran. :Java test output shows what the JVM printed.'
  end

  util.notify(msg, failed > 0 and vim.log.levels.ERROR or vim.log.levels.INFO)
  require('java-tools.tools.test.panel').render()

  if run.opts.coverage then
    require('java-tools.tools.test.coverage').load(run)
  end

  vim.api.nvim_exec_autocmds('User', { pattern = 'JavaToolsTestDone', data = { summary = run.summary } })
end

return M
