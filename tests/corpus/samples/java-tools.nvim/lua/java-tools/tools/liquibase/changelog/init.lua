---@mod java-tools.tools.liquibase.changelog changelog files
---
---@brief [[
---Finds the master changelog the way Spring Boot does (`spring.liquibase.change-log`,
---by default `classpath:db/changelog/db.changelog-master.yaml`), follows `include`
---and `includeAll`, and reads YAML, XML, JSON and formatted SQL changelogs into one
---list of change sets with their changes, in the order Liquibase runs them.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.liquibase.Change
---@field type string Like `createTable`.
---@field attrs table<string, any> Attributes of the change, columns and SQL excluded.
---@field columns { attrs: table<string, any>, constraints: table<string, any>, row: integer }[]
---@field sql? string For `sql`, `sqlFile` and formatted SQL change sets.
---@field row integer 0-based row in the file.

---@class java-tools.liquibase.ChangeSet
---@field id string
---@field author string
---@field file string
---@field row integer
---@field changes java-tools.liquibase.Change[]
---@field volatile boolean Runs more than once or only in some contexts.

---@class java-tools.liquibase.Changelog
---@field master string|nil
---@field files string[] Every changelog read, in order.
---@field changesets java-tools.liquibase.ChangeSet[]
---@field errors { file: string, row: integer, message: string }[]

local FORMATS = { yaml = 'yaml', yml = 'yaml', xml = 'xml', json = 'json', sql = 'sql' }

---Format of a changelog by its extension.
---@param path string
---@return 'yaml'|'xml'|'json'|'sql'|nil
function M.format(path)
  return FORMATS[(path:match('%.(%w+)$') or ''):lower()]
end

---Resolves a classpath or relative location against the resource roots.
---@param root string
---@param loc string
---@param from? string Directory of the including changelog, for relative paths.
---@return string|nil
function M.resolve(root, loc, from)
  loc = vim.trim(loc):gsub('^classpath%*?:', ''):gsub('^/', '')

  if from then
    local p = vim.fs.normalize(vim.fs.joinpath(from, loc))

    if util.exists(p) then
      return p
    end
  end

  if vim.startswith(loc, 'file:') then
    local p = loc:gsub('^file:', '')
    return util.exists(p) and p or nil
  end

  for _, kind in ipairs { 'resources', 'test-resources' } do
    for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, kind)) do
      local p = vim.fs.joinpath(dir, loc)

      if util.exists(p) then
        return p
      end
    end
  end

  local p = vim.fs.normalize(vim.fs.joinpath(root, loc))

  return util.exists(p) and p or nil
end

---Path of the master changelog, or nil when the project has none.
---@param root string
---@return string|nil
function M.master(root)
  local schema = require('java-tools.tools.flyway.schema')
  local configured = schema.app_property(root, 'spring.liquibase.change-log')

  if configured then
    return M.resolve(root, configured)
  end

  for _, name in ipairs {
    'db/changelog/db.changelog-master.yaml',
    'db/changelog/db.changelog-master.yml',
    'db/changelog/db.changelog-master.xml',
    'db/changelog/db.changelog-master.json',
    'db/changelog/db.changelog-master.sql',
    'db/changelog/changelog-master.yaml',
    'db/changelog/changelog-master.xml',
  } do
    local p = M.resolve(root, name)

    if p then
      return p
    end
  end
end

---Reads one changelog file.
---@param path string
---@return java-tools.liquibase.ChangeSet[] sets, table includes, string|nil err
function M.read(path)
  local text = util.file_text(path)

  if not text then
    return {}, {}, 'cannot read'
  end

  local fmt = M.format(path)

  if not fmt then
    return {}, {}, 'unknown changelog format'
  end

  return require('java-tools.tools.liquibase.changelog.read').read(path, text, fmt)
end

---Loads the master changelog and everything it includes.
---@param root string
---@param master? string
---@return java-tools.liquibase.Changelog
function M.load(root, master)
  master = master or M.master(root)
  local result = { master = master, files = {}, changesets = {}, errors = {} }
  local seen = {}

  local function visit(path, depth)
    if seen[path] or depth > 30 then
      return
    end

    seen[path] = true
    result.files[#result.files + 1] = path
    local sets, includes, err = M.read(path)

    if err then
      result.errors[#result.errors + 1] = { file = path, row = 0, message = err }
    end

    vim.list_extend(result.changesets, sets)

    local dir = vim.fs.dirname(path)

    for _, inc in ipairs(includes) do
      if inc.file then
        local p = M.resolve(root, inc.file, inc.relative and dir or nil) or M.resolve(root, inc.file, dir)

        if p then
          visit(p, depth + 1)
        else
          result.errors[#result.errors + 1] = { file = path, row = inc.row, message = 'missing ' .. inc.file }
        end
      elseif inc.path then
        local d = inc.relative and vim.fs.normalize(vim.fs.joinpath(dir, inc.path)) or M.resolve(root, inc.path)

        if d and util.is_dir(d) then
          local files = {}

          for name, kind in vim.fs.dir(d) do
            if kind == 'file' and M.format(name) then
              files[#files + 1] = vim.fs.joinpath(d, name)
            end
          end

          table.sort(files)

          for _, f in ipairs(files) do
            visit(f, depth + 1)
          end
        else
          result.errors[#result.errors + 1] = { file = path, row = inc.row, message = 'missing folder ' .. inc.path }
        end
      end
    end
  end

  if master then
    visit(master, 0)
  end

  return result
end

return M
