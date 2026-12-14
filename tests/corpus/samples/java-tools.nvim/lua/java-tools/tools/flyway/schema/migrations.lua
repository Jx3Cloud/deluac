---@mod java-tools.tools.flyway.schema.migrations migration files
---
---@brief [[
---Finds the SQL a project's schema is built from: Flyway migrations in version
---order, or the schema.sql files Spring runs when there are none.
---@brief ]]

local util = require('java-tools.core.util')

local config = require('java-tools.tools.flyway.schema.config')

local M = {}

---Compares Flyway versions: `1.2` < `1.10` < `2`.
---@param a string
---@param b string
---@return boolean
function M.version_lt(a, b)
  return require('java-tools.core.version').compare(a, b) < 0
end

---Folders that hold the project's Flyway migrations.
---@param root string
---@return string[]
function M.migration_dirs(root)
  local project = require('java-tools.core.project')
  local res = project.source_dirs(root, 'resources')
  local dirs = {}
  local locations = config.app_property(root, 'spring.flyway.locations') or 'classpath:db/migration'

  for loc in locations:gmatch('[^,]+') do
    loc = vim.trim(loc)
    local fs = loc:match('^filesystem:(.+)')

    if fs then
      local p = vim.fs.normalize(vim.fs.joinpath(root, fs))

      if util.is_dir(p) then
        dirs[#dirs + 1] = p
      end
    else
      local rel = loc:gsub('^classpath:', ''):gsub('{vendor}', '*')

      for _, r in ipairs(res) do
        for _, p in ipairs(util.glob(r, rel)) do
          if util.is_dir(p) then
            dirs[#dirs + 1] = p
          end
        end
      end
    end
  end

  return dirs
end

---@class java-tools.flyway.Migration
---@field version string|nil Nil for repeatable ones.
---@field description string
---@field path string
---@field repeatable boolean

---Migrations of a project, in the order Flyway runs them.
---@param root string
---@return java-tools.flyway.Migration[]
function M.migrations(root)
  local list = {}

  for _, dir in ipairs(M.migration_dirs(root)) do
    for name, kind in vim.fs.dir(dir, { depth = 10 }) do
      if kind == 'file' and name:match('%.sql$') then
        local base = vim.fs.basename(name)
        local v, d = base:match('^[Vv]([%d._]+)__(.+)%.sql$')
        local r = base:match('^[Rr]__(.+)%.sql$')

        if v then
          list[#list + 1] = {
            version = v:gsub('_', '.'),
            description = d:gsub('_', ' '),
            path = vim.fs.joinpath(dir, name),
            repeatable = false,
          }
        elseif r then
          list[#list + 1] =
            { version = nil, description = r:gsub('_', ' '), path = vim.fs.joinpath(dir, name), repeatable = true }
        end
      end
    end
  end

  table.sort(list, function(a, b)
    if a.repeatable ~= b.repeatable then
      return not a.repeatable
    end

    if a.repeatable then
      return a.description < b.description
    end

    return M.version_lt(a.version, b.version)
  end)

  return list
end

---schema.sql files Spring runs when there is no Flyway.
---@param root string
---@return string[]
function M.init_scripts(root)
  local files = {}
  local loc = config.app_property(root, 'spring.sql.init.schema-locations')

  for _, r in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
    if loc then
      for l in loc:gmatch('[^,]+') do
        local rel = vim.trim(l):gsub('^optional:', ''):gsub('^classpath:', '')
        local p = vim.fs.joinpath(r, rel)

        if util.exists(p) then
          files[#files + 1] = p
        end
      end
    else
      for name, kind in vim.fs.dir(r, { depth = 3 }) do
        if kind == 'file' and vim.fs.basename(name):match('^schema.*%.sql$') then
          files[#files + 1] = vim.fs.joinpath(r, name)
        end
      end
    end
  end

  table.sort(files)

  return files
end

return M
