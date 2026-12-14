---@mod java-tools.tools.spring.http.runner which plugin runs the requests
---
---@brief [[
---Both rest.nvim and kulala.nvim are optional and only looked for when a request runs or
---a code lens is asked for. `tools.http.runner` ('rest' or 'kulala') names the one to use.
---Without it rest.nvim is used when installed, else kulala.nvim, else nothing: the files
---are still written, and the health check says either plugin would run them.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---In the order they are tried when the config names none.
local MODULES = {
  rest = 'java-tools.tools.spring.http.rest',
  kulala = 'java-tools.tools.spring.http.kulala',
}

M.ORDER = { 'rest', 'kulala' }

---The runner module to use, or nil when none is installed.
---@return table|nil
function M.pick()
  local chosen = require('java-tools.config.internal').tool('http').runner
  local names = MODULES[chosen] and { chosen } or M.ORDER

  for _, name in ipairs(names) do
    local runner = require(MODULES[name])

    if runner.available() then
      return runner
    end
  end
end

---@return boolean
function M.available()
  return M.pick() ~= nil
end

---Runs `action` ('run' or 'run_all') with the chosen runner, or says what to install.
---@param action string
local function dispatch(action)
  local runner = M.pick()

  if not runner then
    util.warn('No runner for .http files. Install rest.nvim or kulala.nvim.')
    return
  end

  local ok, err = pcall(runner[action])

  if not ok then
    util.error(('%s failed: %s'):format(runner.NAME, err))
  end
end

---Runs the request under the cursor of the current `.http` buffer.
function M.run()
  dispatch('run')
end

---Runs every request of the current `.http` buffer.
function M.run_all()
  dispatch('run_all')
end

return M
