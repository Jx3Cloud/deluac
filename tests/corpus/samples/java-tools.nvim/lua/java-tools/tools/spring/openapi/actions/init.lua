---@mod java-tools.tools.spring.openapi.actions OpenAPI actions
---
---@brief [[
---The implementations of the openapi actions, gathered from the modules that hold
---them. They are loaded the first time an action runs.
---@brief ]]

local P = 'java-tools.tools.spring.openapi.actions.'

return vim.tbl_extend(
  'error',
  require(P .. 'spec'),
  require(P .. 'setup'),
  require(P .. 'generate'),
  require(P .. 'tools')
)
