---@mod java-tools.tools.flyway.schema.cache cached schema
---
---@brief [[
---Builds the schema of a project from its migrations and keeps it until a file or an
---open buffer of one changes. Whether one did is looked up when something could have
---changed them (see `java-tools.core.watch`), not on every call.
---@brief ]]

local util = require('java-tools.core.util')

local watch = require('java-tools.core.watch')
local model = require('java-tools.tools.flyway.schema.model')
local replay = require('java-tools.tools.flyway.schema.replay')
local sources = require('java-tools.tools.flyway.schema.migrations')

local M = {}

local cache = {} ---@type table<string, { stamp: string, schema: java-tools.sql.Schema }>

---Changes when one of the files does: its changedtick when open in a buffer, else its mtime.
---@param files string[]
---@return string
function M.stamp_of(files)
  local open = {}

  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    if vim.api.nvim_buf_is_loaded(buf) then
      open[vim.fs.normalize(vim.api.nvim_buf_get_name(buf))] = buf
    end
  end

  local parts = {}

  for _, f in ipairs(files) do
    local buf = open[f]

    if buf then
      parts[#parts + 1] = f .. '#' .. vim.api.nvim_buf_get_changedtick(buf)
    else
      parts[#parts + 1] = f .. '@' .. tostring(util.mtime(f))
    end
  end

  return table.concat(parts, '|')
end

---The schema of a project, from cache when nothing changed.
---@param root string
---@return java-tools.sql.Schema
function M.get(root)
  local c = cache[root]

  if c and watch.valid(root, 'schema') then
    return c.schema
  end

  -- A Liquibase project builds its schema from changelogs. JPA checks and SQL
  -- completion read it through here either way.
  local liquibase = require('java-tools.core.tools').get('liquibase')

  if liquibase and liquibase.active(root) then
    local schema = liquibase.schema(root)
    cache[root] = { stamp = '', schema = schema }
    watch.mark(root, 'schema', {})

    return schema
  end

  local migrations = sources.migrations(root)
  local files = vim.tbl_map(function(m)
    return m.path
  end, migrations)

  if #files == 0 then
    files = sources.init_scripts(root)
  end

  local stamp = M.stamp_of(files)

  if c and c.stamp == stamp then
    watch.mark(root, 'schema', files)

    return c.schema
  end

  local schema = model.empty()
  schema.files = files
  schema.versions = migrations

  for _, f in ipairs(files) do
    local text = util.file_text(f)

    if text then
      replay.replay(schema, text, f)
    end
  end

  cache[root] = { stamp = stamp, schema = schema }
  watch.mark(root, 'schema', files)

  return schema
end

return M
