---@mod java-tools.tools.spring.actions.http Spring HTTP requests
---
---@brief [[
---Writes a request for the endpoint under the cursor into an `.http` file and, with
---a runner installed (rest.nvim or kulala.nvim), offers to run it.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local index = require('java-tools.java.index')

local M = {}

---The request mapping of the method under the cursor.
---@param root string
---@return java-tools.index.Mapping|nil
local function mapping_at_cursor(root)
  local path = vim.api.nvim_buf_get_name(0)
  local row = vim.fn.line('.') - 1
  local best

  -- The last mapping whose annotations start at or above the cursor.
  for _, m in ipairs(index.model(root).mappings) do
    if m.path_file == path then
      local first = m.method.row

      for _, a in ipairs(m.method.annotations) do
        first = math.min(first, a.row)
      end

      if first <= row and (not best or m.method.row > best.method.row) then
        best = m
      end
    end
  end

  return best
end

---Writes the request of the endpoint under the cursor to http/{Controller}.http, opens it
---and offers to run it.
---@param root string
function M.http(root)
  async.run(function()
    index.wait(root)
    local m = mapping_at_cursor(root)

    if not m then
      local list = index.model(root).mappings
      m = ui.pick_one(list, 'Endpoint', function(x)
        return x.verb .. ' ' .. x.path
      end)
    end

    if m then
      require('java-tools.tools.spring.http.send').run(root, m, true)
    end
  end)
end

return M
