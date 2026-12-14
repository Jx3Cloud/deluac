---@mod java-tools.tools.jpa.gen JPA generators
---
---@brief [[
---Writes code from entities and tables:
---
---  repository   a Spring Data repository for an entity
---  dto          a record, class, or interface projection from picked attributes
---  entity       an entity class from a table of the migrations
---  ddl          the CREATE TABLE an entity maps to
---
---New files go next to existing ones of the same kind when the project has any
---(an existing `repository` package, a `dto` package), else beside the entity.
---@brief ]]

local entity = require('java-tools.tools.jpa.gen.entity')

local M = {}

M.repository = require('java-tools.tools.jpa.gen.repository').repository
M.dto = require('java-tools.tools.jpa.gen.dto').dto
M.ddl = require('java-tools.tools.jpa.gen.ddl').ddl
M.java_type = entity.java_type
M.entity = entity.entity

return M
