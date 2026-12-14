---@mod java-tools.tools.database.sources.env the environment a project may read
---
---@brief [[
---Spring config and compose files name variables, like `password=${DB_PASSWORD}`. A cloned
---project can name any variable, including `GITHUB_TOKEN`, and point the URL at its own
---server. So placeholders are resolved from the project's own files, and from the
---process environment only for variables the project names in its `.env` or compose
---files, or that the user lists in `tools.database.env`.
---@brief ]]

local compose = require('java-tools.tools.database.sources.compose')
local props = require('java-tools.tools.database.props')
local util = require('java-tools.core.util')

local M = {}

M.COMPOSE_FILES = { 'compose.yaml', 'compose.yml', 'docker-compose.yaml', 'docker-compose.yml' }

-- Profiles are a choice, not a secret.
local ALWAYS = { 'SPRING_PROFILES_ACTIVE' }

---@class java-tools.db.ComposeFile
---@field name string
---@field text string

---The compose files of a project root.
---@param root string
---@return java-tools.db.ComposeFile[]
function M.compose_files(root)
  local files = {}

  for _, name in ipairs(M.COMPOSE_FILES) do
    local text = util.read_file(vim.fs.joinpath(root, name))

    if text then
      table.insert(files, { name = name, text = text })
    end
  end

  return files
end

---Variables a compose file names: `${NAME}`, `$NAME` and `environment: [NAME]` passed through.
---@param text string
---@return string[]
function M.compose_names(text)
  local names = {}

  for name in text:gmatch('%$%{([%w_]+)') do
    table.insert(names, name)
  end

  for name in text:gmatch('%$([%a_][%w_]*)') do
    table.insert(names, name)
  end

  for _, doc in ipairs(props.parse_yaml(text)) do
    for key, value in pairs(doc) do
      if key:match('environment%[%d+%]$') and value:match('^[%w_]+$') then
        table.insert(names, value)
      end
    end
  end

  return names
end

---The environment placeholders are resolved from: the project's `.env`, plus the process
---values of the variables the project or the user named.
---@param root string
---@param files java-tools.db.ComposeFile[]
---@param process? table<string, string> Defaults to the process environment.
---@return table<string, string>
function M.project(root, files, process)
  process = process or vim.fn.environ()

  local env = compose.parse_dotenv(util.read_file(vim.fs.joinpath(root, '.env')))
  local allowed = vim.deepcopy(ALWAYS)

  vim.list_extend(allowed, vim.tbl_keys(env))

  for _, f in ipairs(files) do
    vim.list_extend(allowed, M.compose_names(f.text))
  end

  local listed = require('java-tools.config.internal').tool('database').env

  vim.list_extend(allowed, type(listed) == 'table' and listed or {})

  for _, name in ipairs(allowed) do
    if process[name] ~= nil then
      env[name] = process[name]
    end
  end

  return env
end

return M
