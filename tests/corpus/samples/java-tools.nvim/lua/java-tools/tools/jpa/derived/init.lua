---@mod java-tools.tools.jpa.derived Spring Data query methods
---
---@brief [[
---Reads Spring Data derived query method names like
---`findDistinctTop3ByCompanyNameAndStatusInOrderByPostedDateDesc` against the
---repository's entity: every property must exist, nested ones too.
---
---Also proposes how a half-typed method name can go on.
---@brief ]]

local check = require('java-tools.tools.jpa.derived.check')
local complete = require('java-tools.tools.jpa.derived.complete')
local names = require('java-tools.tools.jpa.derived.names')
local property = require('java-tools.tools.jpa.derived.property')

local M = {}

M.SUBJECTS = names.SUBJECTS
M.OPERATORS = names.OPERATORS
M.split_operator = names.split_operator
M.split_criteria = names.split_criteria
M.order_parts = names.order_parts
M.property = property.resolve
M.check = check.run
M.complete = complete.run

return M
