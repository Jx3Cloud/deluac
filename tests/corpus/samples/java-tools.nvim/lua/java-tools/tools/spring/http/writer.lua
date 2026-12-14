---@mod java-tools.tools.spring.http.writer writing requests into .http files
---
---@brief [[
---The one way requests get into a file, for the endpoint under the cursor, the code lens
---and the OpenAPI spec alike. Requests are added or replaced by name, so writing the same
---endpoint twice never repeats it and requests the user wrote stay. The `http-client.env.json`
---beside the file gets the `host` and `token` variables the requests use.
---@brief ]]

local env = require('java-tools.tools.spring.http.env')
local format = require('java-tools.tools.spring.http.format')
local util = require('java-tools.core.util')

local M = {}

---Writes requests into a file and their variables into the environment file beside it.
---@param path string
---@param requests java-tools.http.Request[]
---@param vars table<string, string>
---@return integer|nil row Line of the first request, nil when the file could not be written.
function M.write(path, requests, vars)
  local text = util.read_file(path) or ''

  for _, req in ipairs(requests) do
    text = format.upsert(text, req)
  end

  if not util.write_file(path, text) then
    util.error('Could not write ' .. path)
    return nil
  end

  local ok, why = env.update(vim.fs.dirname(path), vars)

  if not ok then
    util.warn(why or 'Could not write ' .. env.FILE)
  end

  return requests[1] and format.row_of(text, requests[1].name) or 1
end

---Opens a file, reloaded when it was already open, with the cursor on a line.
---@param path string
---@param row integer
function M.open(path, row)
  vim.cmd.edit(vim.fn.fnameescape(path))
  vim.cmd.checktime()
  vim.api.nvim_win_set_cursor(0, { math.min(row, vim.api.nvim_buf_line_count(0)), 0 })
end

return M
