---@mod java-tools.tools.spring.http.rest the rest.nvim runner
---
---@brief [[
---rest.nvim sends the requests with curl. It reads variables from `.env` files, not from
---`http-client.env.json`, so before a request runs the `local` environment of the nearest
---`http-client.env.json` is written to a private `.env` file that rest.nvim loads for that
---buffer only. Your session's environment is never touched, and an env file you picked
---yourself with `:Rest env` wins. It is only required at the moment a request runs, never
---when java-tools loads.
---@brief ]]

local env = require('java-tools.tools.spring.http.env')
local util = require('java-tools.core.util')

local M = {}

M.NAME = 'rest'
M.PLUGIN = 'rest.nvim (https://github.com/rest-nvim/rest.nvim)'

---@return boolean
function M.available()
  return (pcall(require, 'rest-nvim'))
end

---Points rest.nvim at a private `.env` file with the `local` environment, for this buffer.
local function load_env()
  local buf = vim.api.nvim_get_current_buf()

  -- An env file the user selected stays theirs.
  if vim.b[buf]._rest_nvim_env_file and not vim.b[buf].java_tools_env then
    return
  end

  local dir = vim.fs.dirname(vim.api.nvim_buf_get_name(buf))
  local lines = {}

  for key, value in pairs(env.vars(dir)) do
    table.insert(lines, key .. '=' .. value)
  end

  if #lines == 0 then
    return
  end

  table.sort(lines)

  local cache = vim.fn.stdpath('cache') --[[@as string]]
  local path = vim.fs.joinpath(cache, 'java-tools', 'http', vim.fn.sha256(dir):sub(1, 16) .. '.env')
  util.write_file(path, table.concat(lines, '\n') .. '\n', { private = true })

  vim.b[buf]._rest_nvim_env_file = path
  vim.b[buf].java_tools_env = true
end

---Runs the request under the cursor of the current `.http` buffer.
function M.run()
  load_env()
  require('rest-nvim.request').run()
end

---Runs every named request of the current `.http` buffer, one after the other.
function M.run_all()
  load_env()

  for _, name in ipairs(require('rest-nvim.parser').get_request_names(vim.api.nvim_get_current_buf())) do
    require('rest-nvim.request').run(name)
  end
end

return M
