---@mod java-tools.tools.test.output output of a test run
---
---@brief [[
---Collects what a test process prints. A test that logs in a loop would otherwise grow
---the list without end, so a run keeps a fixed number of lines, each cut to a fixed
---width, and says so once when more came.
---@brief ]]

local M = {}

M.MAX_LINES = 20000
M.MAX_WIDTH = 4000

---Adds the lines of a chunk to `run.output`, within the limits.
---@param run { output: string[] }
---@param data string
function M.append(run, data)
  for _, line in ipairs(vim.split(data, '\n', { plain = true, trimempty = true })) do
    local n = #run.output

    if n > M.MAX_LINES then
      return
    end

    run.output[n + 1] = n == M.MAX_LINES and '... more output was dropped' or line:sub(1, M.MAX_WIDTH)
  end
end

---A `vim.system` output handler that fills `run.output`.
---@param run { output: string[] }
---@return fun(err: string|nil, data: string|nil)
function M.collector(run)
  return function(_, data)
    if data then
      vim.schedule(function()
        M.append(run, data)
      end)
    end
  end
end

return M
