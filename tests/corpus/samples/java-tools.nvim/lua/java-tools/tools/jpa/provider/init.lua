---@mod java-tools.tools.jpa.provider JPA language features
---
---@brief [[
---What the jpa tool answers through the `java-tools` server: JPQL/HQL completion,
---diagnostics, hover and definitions inside query strings, SQL inside native queries,
---Spring Data query method names, entity inspections, annotation docs, and the
---ddl-auto check in application properties.
---@brief ]]

local M = {}

M.completion = require('java-tools.tools.jpa.provider.completion').completion
M.definition = require('java-tools.tools.jpa.provider.definition').definition
M.hover = require('java-tools.tools.jpa.provider.hover').hover

local diagnostics = require('java-tools.tools.jpa.provider.diagnostics')
local actions = require('java-tools.tools.jpa.provider.actions')

M.diagnostics = diagnostics.diagnostics
M.properties_diagnostics = diagnostics.properties_diagnostics
M.code_actions = actions.code_actions
M.commands = actions.commands

return M
