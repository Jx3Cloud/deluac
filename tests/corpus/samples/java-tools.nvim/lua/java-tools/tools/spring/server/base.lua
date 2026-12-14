---@mod java-tools.tools.spring.server.base Spring server basics
---
---@brief [[
---The name of the server, finding its client, running a command on it, and telling
---which files are application properties or YAML.
---@brief ]]

local M = {}

M.NAME = 'spring-boot'

---@return vim.lsp.Client|nil
function M.client()
  return vim.lsp.get_clients({ name = M.NAME })[1]
end

function M.is_app_props(name)
  local base = vim.fs.basename(name)
  return base:match('^application.*%.properties$') ~= nil or base:match('^bootstrap.*%.properties$') ~= nil
end

function M.is_app_yml(name)
  local base = vim.fs.basename(name)
  return base:match('^application.*%.ya?ml$') ~= nil or base:match('^bootstrap.*%.ya?ml$') ~= nil
end

---Runs a command on the Spring Boot server.
---@param command string
---@param args any[]
---@param cb? fun(err: any, result: any)
function M.execute(command, args, cb)
  local client = M.client()

  if client then
    ---@diagnostic disable-next-line: param-type-mismatch
    client:request('workspace/executeCommand', { command = command, arguments = args }, cb or function() end)
  elseif cb then
    cb { message = 'Spring Boot server is not running' }
  end
end

return M
