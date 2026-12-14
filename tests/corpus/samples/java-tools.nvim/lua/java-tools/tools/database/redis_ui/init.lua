---@mod java-tools.tools.database.redis_ui Redis key browser and console
---
---@brief [[
---The key browser lists keys matching a pattern (SCAN, never KEYS), with their
---type and TTL.
---
---Keys in the browser:
---  <CR>  show the value, laid out for its type
---  /     change the pattern
---  r     reload
---  dd    delete the key (asks first)
---  R     rename the key
---  t     set the TTL in seconds (-1 removes it)
---  c     open the command console
---  q     close, ? help
---
---In the console, <CR> on a line runs it like redis-cli and prints the reply below.
---@brief ]]

local console = require('java-tools.tools.database.redis_ui.console')

local M = {}

M.open = require('java-tools.tools.database.redis_ui.browser').open
M.show_value = require('java-tools.tools.database.redis_ui.value').show_value
M.run_line = console.run_line
M.console = console.console

return M
