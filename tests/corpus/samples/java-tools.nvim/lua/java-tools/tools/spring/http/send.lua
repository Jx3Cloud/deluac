---@mod java-tools.tools.spring.http.send sending the request of an endpoint
---
---@brief [[
---Writes the request of a controller method into `http/{Controller}.http` of the project,
---and opens it. The code lens and `:Java http run` run it through the runner from there.
---@brief ]]

local request = require('java-tools.tools.spring.http.request')
local runner = require('java-tools.tools.spring.http.runner')
local writer = require('java-tools.tools.spring.http.writer')

local M = {}

---Writes or updates the request of a mapping.
---@param root string
---@param m java-tools.index.Mapping
---@return string|nil path, integer|nil row
function M.write(root, m)
  local path = vim.fs.joinpath(root, 'http', m.type.name .. '.http')
  local row = writer.write(path, { request.of(root, m) }, request.vars(root))

  return row and path or nil, row
end

---Writes the request, opens it and runs it, when rest.nvim or kulala.nvim is there.
---@param root string
---@param m java-tools.index.Mapping
---@param ask? boolean Ask before running. The code lens runs without asking.
function M.run(root, m, ask)
  local path, row = M.write(root, m)

  if not path or not row then
    return
  end

  writer.open(path, row)

  if not runner.available() then
    return
  end

  if not ask or require('java-tools.core.ui').confirm('Run the request now?') then
    runner.run()
  end
end

return M
