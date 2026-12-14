---@mod java-tools.tools.spring.http.lens the Send request code lens
---
---@brief [[
---Puts "Send request" over every controller method with a request mapping, when a runner
---(rest.nvim or kulala.nvim) is installed. Clicking it writes or updates the request in
---`http/{Controller}.http` and runs it.
---@brief ]]

local async = require('java-tools.core.async')
local index = require('java-tools.java.index')
local lsputil = require('java-tools.java.lsputil')
local request = require('java-tools.tools.spring.http.request')
local runner = require('java-tools.tools.spring.http.runner')

local M = {}

M.COMMAND = 'java-tools.http.send'

---@param ctx java-tools.server.Ctx
---@return lsp.CodeLens[]|nil
function M.code_lens(ctx)
  if ctx.filetype ~= 'java' or not runner.available() or not index.is_built(ctx.root) then
    return nil
  end

  local out = {}

  for _, m in ipairs(index.model(ctx.root).mappings) do
    if m.path_file == ctx.path then
      local pos = lsputil.pos(ctx.lines, m.method.row, m.method.col)

      out[#out + 1] = {
        range = { start = pos, ['end'] = pos },
        command = {
          title = 'Send request',
          command = M.COMMAND,
          arguments = { { root = ctx.root, path = ctx.path, row = m.method.row } },
        },
      }
    end
  end

  return out
end

---Runs the lens: writes the request of the method and sends it.
---@param args { root: string, path: string, row: integer }[]
function M.send(args)
  local target = args[1]

  async.run(function()
    local m = target and request.mapping_at(target.root, target.path, target.row)

    if m then
      require('java-tools.tools.spring.http.send').run(target.root, m)
    end
  end)
end

return M
