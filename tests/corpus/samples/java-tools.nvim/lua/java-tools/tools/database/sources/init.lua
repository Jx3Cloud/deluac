---@mod java-tools.tools.database.sources finding datasources
---
---@brief [[
---Finds the databases a project talks to, the way Spring Boot would:
---
---  Spring config  spring.datasource.*, spring.r2dbc.*, spring.data.redis.* and the
---                 legacy spring.redis.*, for the default profile and each profile
---                 that has its own file or document
---  Compose        postgres, mysql, mariadb, sqlserver, oracle and redis services of
---                 compose.yaml, as spring-boot-docker-compose connects to them
---  Saved          connections added with `:Java database add`, kept per project
---
---Passwords of saved connections are only written when you ask for it. Otherwise
---they are asked once per session.
---
---A project's files are not trusted with your environment. A placeholder like
---`${DB_PASSWORD}` is resolved from the project's own properties, its `.env` and
---compose files, and from a process environment variable only when the project names
---it in `.env` or compose, or you list it in `tools.database.env`, like
---`env = { 'DB_PASSWORD' }`. Before the first connection to a host from a project that
---is not this machine, a compose service or a saved connection, you are asked.
---@brief ]]

local compose = require('java-tools.tools.database.sources.compose')
local env = require('java-tools.tools.database.sources.env')
local props = require('java-tools.tools.database.props')
local saved = require('java-tools.tools.database.sources.saved')
local spring = require('java-tools.tools.database.sources.spring')
local urls = require('java-tools.tools.database.sources.urls')

local M = {}

M.compose_interpolate = compose.compose_interpolate
M.from_compose = compose.from_compose
M.parse_dotenv = compose.parse_dotenv
M.saved_file = saved.saved_file
M.saved = saved.saved
M.save = saved.save
M.DRIVERS = urls.DRIVERS
M.short_name = urls.short_name
M.driver_for = urls.driver_for
M.r2dbc_to_jdbc = urls.r2dbc_to_jdbc
M.parse_redis_url = urls.parse_redis_url
M.from_props = spring.from_props
M.profiles = spring.profiles

---Where other tools add datasources, like the containers Testcontainers started. A provider has
---`discover(root)`, which returns sources, and `stamp(root)`, a string that changes when they do.
---@type table<string, { discover: fun(root: string): java-tools.db.Source[], stamp: fun(root: string): string }>
M.providers = {}

---Adds a source of datasources. Registering a name again replaces it.
---@param name string
---@param provider { discover: fun(root: string): java-tools.db.Source[], stamp: fun(root: string): string }
function M.register(name, provider)
  M.providers[name] = provider
end

---Changes when the datasources of any provider may have changed.
---@param root string
---@return string
function M.provider_stamp(root)
  local parts = {}

  for name, provider in pairs(M.providers) do
    table.insert(parts, name .. '@' .. provider.stamp(root))
  end

  table.sort(parts)

  return table.concat(parts, '|')
end

---Passwords typed or entered this session, by source id. Never written to disk.
---@type table<string, string>
M.session_passwords = {}

---@class java-tools.db.Source
---@field id string Stable id, unique in the project.
---@field name string
---@field kind 'jdbc'|'redis'
---@field url? string JDBC URL.
---@field user? string
---@field password? string
---@field driver? string Driver class.
---@field host? string Redis host.
---@field port? integer Redis port.
---@field db? integer Redis database.
---@field origin string Where it came from.
---@field note? string Something to tell the user, like in-memory H2.
---@field h2? { db: string, console: boolean, console_path: string, port: integer } In-memory H2 and its console.
---@field resources? string The resources folder whose properties declare it.
---@field saved? boolean
---@field save_password? boolean

---Every datasource of a project, deduplicated by where it points. Placeholders in the
---project's files read the process environment only for variables the project or the
---user named, see |java-tools.tools.database.sources.env|.
---@param root string
---@return java-tools.db.Source[]
function M.discover(root)
  local project = require('java-tools.core.project')
  local files = env.compose_files(root)
  local penv = env.project(root, files)
  local list = {}
  local seen = {}
  local services = {}
  local composed = {}

  for _, f in ipairs(files) do
    for _, doc in ipairs(props.parse_yaml(f.text)) do
      services = vim.tbl_extend('force', services, compose.services(doc))

      for _, s in ipairs(M.from_compose(doc, penv, f.name)) do
        table.insert(composed, s)
      end
    end
  end

  local function add(src)
    local key = src.kind == 'redis' and ('redis://' .. src.host .. ':' .. src.port .. '/' .. (src.db or 0))
      or (src.url .. '|' .. (src.user or ''))

    if not seen[key] then
      seen[key] = true
      src.id = src.id or vim.fn.sha256(key):sub(1, 10)
      src.root = root
      src.services = services
      table.insert(list, src)
    end
  end

  for _, s in ipairs(M.saved(root)) do
    add(s)
  end

  for _, dir in ipairs(project.source_dirs(root, 'resources')) do
    local rel = dir:sub(#root + 2)
    local cfg = props.load(dir, nil, penv)

    local label = rel .. (#cfg.profiles > 0 and (' (' .. table.concat(cfg.profiles, ',') .. ')') or '')

    for _, s in ipairs(spring.from_props(cfg.props, label)) do
      s.resources = dir
      add(s)
    end

    for _, p in ipairs(spring.profiles(dir)) do
      local pcfg = props.load(dir, { p }, penv)

      for _, s in ipairs(spring.from_props(pcfg.props, rel .. ' (' .. p .. ')')) do
        s.resources = dir
        add(s)
      end
    end
  end

  for _, s in ipairs(composed) do
    add(s)
  end

  for _, provider in pairs(M.providers) do
    for _, s in ipairs(provider.discover(root)) do
      add(s)
    end
  end

  return list
end

return M
