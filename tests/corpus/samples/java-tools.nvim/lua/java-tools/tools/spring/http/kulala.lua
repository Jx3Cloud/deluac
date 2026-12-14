---@mod java-tools.tools.spring.http.kulala the kulala.nvim runner
---
---@brief [[
---kulala.nvim sends the requests, shows the responses and reads `http-client.env.json`
---itself. It is only required at the moment a request runs, never when java-tools loads.
---@brief ]]

local env = require('java-tools.tools.spring.http.env')
local util = require('java-tools.core.util')

local M = {}

M.NAME = 'kulala'
M.PLUGIN = 'kulala.nvim (https://github.com/dont-be-evil-company/kulala.nvim)'

---The kulala module, or nil when kulala.nvim is not installed.
---@return table|nil
local function get()
  local ok, kulala = pcall(require, 'kulala')

  return ok and type(kulala) == 'table' and kulala or nil
end

---@return boolean
function M.available()
  return get() ~= nil
end

---The environment kulala uses when none is selected.
---@return string|nil
local function default_env()
  local ok, config = pcall(function()
    return require('kulala.config').get()
  end)

  return ok and type(config) == 'table' and config.default_env or nil
end

---Makes `local` the environment kulala uses for a buffer's folder, unless the user chose
---one or kulala's own default environment exists in the file.
---@param dir string
local function select_env(dir)
  if type(vim.g.kulala_selected_env) == 'string' and vim.g.kulala_selected_env ~= '' then
    return
  end

  local path = vim.fs.find(env.FILE, { path = dir, upward = true, type = 'file' })[1]
  local doc = path and env.decode(util.read_file(path) or '')
  local default = default_env()

  if not (doc and default and doc[default] ~= nil) then
    vim.g.kulala_selected_env = env.ENV
  end
end

---Runs the request under the cursor of the current `.http` buffer.
function M.run()
  select_env(vim.fs.dirname(vim.api.nvim_buf_get_name(0)))
  get().run()
end

---Runs every request of the current `.http` buffer.
function M.run_all()
  select_env(vim.fs.dirname(vim.api.nvim_buf_get_name(0)))
  get().run_all()
end

return M
