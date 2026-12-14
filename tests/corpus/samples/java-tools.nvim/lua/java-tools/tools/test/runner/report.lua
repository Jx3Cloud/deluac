---@mod java-tools.tools.test.runner.report what a test run printed
---
---@brief [[
---Shows the output and the failure of a test result, and opens the comparison of expected
---and actual.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Output lines of a result: what the JVM printed while it ran, or the whole run.
---@param r? java-tools.test.Result
---@return string[]
function M.output_of(r)
  local run = require('java-tools.tools.test.runner').last

  if not run then
    return {}
  end

  local lines = {}

  if r then
    table.insert(lines, ('%s#%s: %s'):format(r.class, r.method or '', r.status))

    if r.message then
      table.insert(lines, r.message)
    end

    if r.expected or r.actual then
      table.insert(lines, 'expected: ' .. tostring(r.expected))
      table.insert(lines, 'actual:   ' .. tostring(r.actual))
    end

    if #r.trace > 0 then
      table.insert(lines, '')
      vim.list_extend(lines, r.trace)
    end

    table.insert(lines, '')
    table.insert(lines, '--- output of the run ---')
  end

  vim.list_extend(lines, run.output)

  return lines
end

---The last result of the test method under the cursor, or nil.
---@return java-tools.test.Result|nil
function M.result_at_cursor()
  local results = require('java-tools.tools.test.results')
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local uri = vim.uri_from_bufnr(0)

  for key, loc in pairs(results.locations) do
    if loc.uri == uri and loc.range.start.line <= row and loc.range['end'].line >= row and key:find('#') then
      return results.state[key]
    end
  end
end

function M.show_output()
  util.scratch('java-tools://test-output', M.output_of(M.result_at_cursor()), { filetype = 'javastacktrace' })
end

---Compares expected and actual of the failed test under the cursor, or of the last
---failure of the last run.
function M.compare()
  local r = M.result_at_cursor()

  if not r or r.status ~= 'failed' then
    local results = require('java-tools.tools.test.results')

    for _, candidate in pairs(results.state) do
      if candidate.status == 'failed' then
        r = candidate
        break
      end
    end
  end

  if not r or r.status ~= 'failed' then
    util.warn('No failed test to compare')
    return
  end

  require('java-tools.tools.test.compare').open(r)
end

return M
