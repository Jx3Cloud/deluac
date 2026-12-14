---@mod java-tools.tools.flyway.schema schema from migrations
---
---@brief [[
---Builds the database schema a project ends up with by replaying its migrations in
---version order: CREATE, ALTER, DROP and RENAME of tables, columns, indexes,
---constraints and sequences. The SQL reader is forgiving and dialect agnostic, with
---PostgreSQL first. Statements it does not understand are skipped.
---
---Sources, in this order:
---  1. Flyway migrations in `spring.flyway.locations`, `db/migration` by default.
---  2. Without any, the schema.sql files Spring runs (`spring.sql.init.schema-locations`,
---     else `schema*.sql` under src/main/resources).
---
---The schema is cached and rebuilt when a file or an open buffer of one changes.
---
---Parts: tokenizer, model, reader and columns (reading SQL), create, alter and replay
---(applying statements), migrations and cache (finding the SQL and caching the
---result), config and dialect (what the project says about its database).
---@brief ]]

local cache = require('java-tools.tools.flyway.schema.cache')
local config = require('java-tools.tools.flyway.schema.config')
local dialect = require('java-tools.tools.flyway.schema.dialect')
local migrations = require('java-tools.tools.flyway.schema.migrations')
local model = require('java-tools.tools.flyway.schema.model')
local replay = require('java-tools.tools.flyway.schema.replay')
local tokenizer = require('java-tools.tools.flyway.schema.tokenizer')

local M = {}

M.tokenize = tokenizer.tokenize
M.statements = tokenizer.statements
M.replay = replay.replay
M.empty = model.empty
M.table = model.table
M.version_lt = migrations.version_lt
M.migration_dirs = migrations.migration_dirs
M.migrations = migrations.migrations
M.app_property = config.app_property
M.dialect = dialect.dialect
M.dialects = dialect.dialects
M.get = cache.get

return M
