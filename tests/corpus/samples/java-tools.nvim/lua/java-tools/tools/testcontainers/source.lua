---@mod java-tools.tools.testcontainers.source running containers as datasources
---
---@brief [[
---Lists the containers this tool started as datasources of the database tool, with their
---mapped port and the credentials their module sets by default. They are on localhost, so
---the database tool's host check lets them through. Registered with
---|java-tools.tools.database.sources|, which finds them next to the compose services.
---@brief ]]

local docker = require('java-tools.tools.testcontainers.docker')
local modules = require('java-tools.tools.testcontainers.modules')

local M = {}

-- How long a failing Docker is left alone, and how long a list of containers is kept.
local BACKOFF_MS = 30000
local REFRESH_MS = 5000

local versions = {} ---@type table<string, integer>
local listed = {} ---@type table<string, java-tools.tc.Running[]>
local asking = {} ---@type table<string, boolean>
local failed_at ---@type number|nil

---@param root string
---@return boolean
local function active(root)
  return require('java-tools.core.project').get(root).uses.testcontainers == true
    and require('java-tools.core.trust').trusted(root)
end

---A datasource for a running container, when its kind is a database.
---@param r java-tools.tc.Running
---@return java-tools.db.Source|nil
local function source_of(r)
  local kind = r.kind
  local port = kind and r.ports[kind.port]

  if not kind or not port then
    return nil
  end

  local origin = 'Testcontainers ' .. r.name

  if kind.redis then
    return {
      id = 'tc:' .. r.name,
      kind = 'redis',
      host = 'localhost',
      port = port,
      db = 0,
      origin = origin,
      name = 'Redis testcontainers:' .. r.field,
    }
  end

  local settings = modules.settings_from(kind, r.env)
  local url = modules.jdbc_url(kind, settings, port)

  if not url then
    return nil
  end

  local driver = require('java-tools.tools.database.sources').driver_for(url)

  return {
    id = 'tc:' .. r.name,
    kind = 'jdbc',
    url = url,
    user = settings.username,
    password = settings.password,
    origin = origin,
    name = ('%s testcontainers:%s'):format(driver and driver.name or 'JDBC', r.field),
  }
end

---What a list of containers amounts to for the database tool, so a list that came out the same
---doesn't make it look again.
---@param list java-tools.tc.Running[]
---@return string
local function signature(list)
  local parts = {}

  for _, r in ipairs(list) do
    local ports = {}

    for container, host in pairs(r.ports) do
      table.insert(ports, container .. '=' .. host)
    end

    table.sort(ports)
    table.insert(parts, r.name .. ' ' .. r.image .. ' ' .. table.concat(ports, ','))
  end

  return table.concat(parts, '\n')
end

---Asks Docker which containers run, unless it is already being asked.
---@param root string
local function ask(root)
  if asking[root] then
    return
  end

  asking[root] = true

  docker.running(root, function(list)
    asking[root] = nil
    failed_at = not list and vim.uv.now() or nil

    if signature(list or {}) ~= signature(listed[root] or {}) then
      listed[root] = list or {}
      versions[root] = (versions[root] or 0) + 1
    end
  end)
end

---Datasources of the containers running for a project, as Docker last said. The answer to
---this call starts the next one, and the stamp changes when it differs.
---@param root string
---@return java-tools.db.Source[]
function M.discover(root)
  if not active(root) or (failed_at and vim.uv.now() - failed_at < BACKOFF_MS) then
    return {}
  end

  ask(root)

  local out = {}

  for _, r in ipairs(listed[root] or {}) do
    out[#out + 1] = source_of(r)
  end

  return out
end

---Changes after `refresh`, and every few seconds so containers started elsewhere show up.
---@param root string
---@return string
function M.stamp(root)
  return ('%d:%d'):format(versions[root] or 0, math.floor(vim.uv.now() / REFRESH_MS))
end

---Makes the database tool look again, after containers started or stopped.
---@param root string
function M.refresh(root)
  versions[root] = (versions[root] or 0) + 1
  failed_at = nil
  ask(root)
end

---Lets the database tool list the containers.
function M.register()
  require('java-tools.tools.database.sources').register('testcontainers', M)
end

return M
