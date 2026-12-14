---@mod java-tools.tools.spring.actions Spring actions
---
---@brief [[
---What the spring tool does on request: pickers for beans, endpoints and symbols,
---configuration files and profiles, property usages, `.http` requests and actuator data.
---@brief ]]

local config = require('java-tools.tools.spring.actions.config')
local pickers = require('java-tools.tools.spring.actions.pickers')

local M = {}

M.beans = pickers.beans
M.endpoints = pickers.endpoints
M.symbols = pickers.symbols
M.profiles = config.profiles
M.config_files = config.config_files
M.config = config.config
M.profile = config.profile
M.port = config.port
M.usages = require('java-tools.tools.spring.actions.usages').usages
M.http = require('java-tools.tools.spring.actions.http').http
M.actuator = require('java-tools.tools.spring.actions.actuator').actuator

return M
