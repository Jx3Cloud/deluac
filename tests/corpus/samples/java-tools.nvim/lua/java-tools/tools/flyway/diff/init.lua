---@mod java-tools.tools.flyway.diff entities against the schema
---
---@brief [[
---Turns entities into DDL, and compares them with the schema the migrations build
---to write the migration that brings the database in line: new tables, join tables,
---new columns, foreign keys, type and nullability changes. Columns the entities no
---longer have come out as commented DROP statements, since dropping data is a choice.
---
---Types follow Hibernate's defaults for the project's database.
---@brief ]]

local changes = require('java-tools.tools.flyway.diff.changes')
local ddl = require('java-tools.tools.flyway.diff.ddl')
local expected = require('java-tools.tools.flyway.diff.expected')
local families = require('java-tools.tools.flyway.diff.families')
local types = require('java-tools.tools.flyway.diff.types')

local M = {}

M.sql_type = types.sql_type
M.expected = expected.expected
M.create_table = ddl.create_table
M.norm_type = families.norm_type
M.family = families.family
M.diff = changes.diff
M.render = changes.render

return M
