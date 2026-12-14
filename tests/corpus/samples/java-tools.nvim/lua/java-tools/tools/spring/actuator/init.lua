---@mod java-tools.tools.spring.actuator live app data
---
---@brief [[
---A live view of a running Spring Boot app through Actuator: JVM metrics (heap,
---threads, GC, CPU, HTTP requests) with sparklines, health, env, beans, request
---mappings and loggers, where a level changes live.
---
---The app's port comes from the run tool, or you're asked. Options:
---
--->lua
---  tools = { actuator = { base_path = '/actuator', user = 'admin', password = 'secret' } }
---<
---
---The app must expose the endpoints, for example in application.properties:
---  management.endpoints.web.exposure.include=health,info,metrics,env,beans,mappings,loggers
---@brief ]]

local function view(name)
  return function(args)
    require('java-tools.tools.spring.actuator.panel').open(args[1], name)
  end
end

local M = {
  desc = 'Live JVM metrics, health, env, beans, mappings and loggers of a running app',
}

M.actions = {
  metrics = { desc = 'Live JVM metrics of a running app', impl = view('metrics') },
  health = { desc = 'Health of a running app', impl = view('health') },
  env = { desc = 'Environment and properties of a running app', impl = view('env') },
  beans = { desc = 'Beans of a running app', impl = view('beans') },
  mappings = { desc = 'Request mappings of a running app', impl = view('mappings') },
  loggers = { desc = 'Loggers of a running app, with live level changes', impl = view('loggers') },
  close = {
    desc = 'Close the actuator panel',
    impl = function()
      require('java-tools.tools.spring.actuator.panel').close()
    end,
  },
}

M.keys = {
  { 'xm', 'metrics', ft = { 'java', 'jproperties', 'yaml', 'xml' } },
  { 'xh', 'health' },
  { 'xL', 'loggers' },
}

function M.health()
  if vim.fn.executable('curl') == 1 then
    vim.health.ok('curl found')
  else
    vim.health.error('curl not found. The actuator tool needs it.')
  end
end

return M
