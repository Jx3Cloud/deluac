---@mod java-tools.tools.run.groups compound run configurations
---
---@brief [[
---A group starts several services together, as one compound configuration:
---each service with its own profiles, environment and port. Before anything starts,
---the group's docker compose services come up, and ports already taken are caught
---so a service doesn't die at startup with "Port 8081 was already in use".
---
---Groups are kept with the run configurations of the workspace folder. In a buffer
---they read like this, and `:w` saves them:
---
---  name: shop
---  compose: postgres, kafka
---
---  service: orders
---    profiles: dev
---    port: 8081
---    env: KAFKA_BOOTSTRAP=localhost:9092
---
---  service: inventory
---@brief ]]

local async = require('java-tools.core.async')
local configs = require('java-tools.tools.run.configs')
local lines = require('java-tools.tools.run.groups.lines')
local member = require('java-tools.tools.run.groups.member')
local util = require('java-tools.core.util')

local M = {
  port_of = member.port_of,
  config_of = member.config_of,
  main_class = member.main_class,
  to_lines = lines.to_lines,
  from_lines = lines.from_lines,
}

---@class java-tools.run.Member
---@field name string Service name, also the app's name.
---@field dir string Service folder.
---@field root string Build root that indexes it.
---@field main? string Fully qualified main class.
---@field profiles? string
---@field env? table<string, string>
---@field port? integer Overrides server.port through SERVER_PORT.

---@class java-tools.run.Group
---@field name string
---@field members java-tools.run.Member[]
---@field compose? string[] Compose services to start first; `*` for all of them.

local COMPOSE_FILES = { 'compose.yaml', 'compose.yml', 'docker-compose.yml', 'docker-compose.yaml' }

---@param root string
---@return java-tools.run.Group[]
function M.list(root)
  return configs.load(root).groups or {}
end

---@param root string
---@param name string
---@return java-tools.run.Group|nil
function M.get(root, name)
  for _, g in ipairs(M.list(root)) do
    if g.name == name then
      return g
    end
  end
end

---Adds or replaces a group by name.
---@param root string
---@param group java-tools.run.Group
---@param old_name? string
function M.put(root, group, old_name)
  local data = configs.load(root)
  data.groups = vim.tbl_filter(function(g)
    return g.name ~= (old_name or group.name) and g.name ~= group.name
  end, data.groups or {})
  table.insert(data.groups, group)
  configs.save(root, data)
end

---@param root string
---@param name string
function M.remove(root, name)
  local data = configs.load(root)
  data.groups = vim.tbl_filter(function(g)
    return g.name ~= name
  end, data.groups or {})
  configs.save(root, data)
end

---Whether nothing listens on a local port. Binding alone may not fail until listen.
---@param port integer
---@return boolean
function M.port_free(port)
  local tcp = vim.uv.new_tcp()

  if not tcp then
    return true
  end

  local ok = tcp:bind('127.0.0.1', port) and tcp:listen(1, function() end)
  tcp:close()

  return ok == 0 or ok == true
end

---@class java-tools.run.Conflict
---@field member java-tools.run.Member
---@field port integer
---@field by string What holds the port.

---Members whose port is taken, by another member of the group, an app of this
---session or another process. An app of the same name doesn't count: it restarts.
---@param group java-tools.run.Group
---@param is_free? fun(port: integer): boolean
---@return java-tools.run.Conflict[]
function M.conflicts(group, is_free)
  is_free = is_free or M.port_free
  local process = require('java-tools.tools.run.process')
  local out, claimed = {}, {}

  for _, m in ipairs(group.members) do
    local port = M.port_of(m)
    local own = process.find(m.name)

    if claimed[port] then
      table.insert(out, { member = m, port = port, by = claimed[port] })
    elseif not (own and own.port == port) then
      local holder

      for _, app in ipairs(process.list()) do
        if app.port == port and app.name ~= m.name and (app.status == 'running' or app.status == 'starting') then
          holder = app.name
        end
      end

      if holder or not is_free(port) then
        table.insert(out, { member = m, port = port, by = holder or 'another process' })
      end
    end

    claimed[port] = claimed[port] or m.name
  end

  return out
end

---The next port from `port` that is free and not in `taken`.
---@param port integer
---@param taken table<integer, boolean>
---@return integer
local function next_free(port, taken)
  for p = port + 1, port + 100 do
    if not taken[p] and M.port_free(p) then
      return p
    end
  end

  return port + 1
end

---The compose file of a group: in the workspace folder, or in a member's.
---@param root string
---@param group java-tools.run.Group
---@return string|nil
function M.compose_file(root, group)
  local dirs = { root }

  for _, m in ipairs(group.members) do
    table.insert(dirs, m.dir)
  end

  for _, dir in ipairs(dirs) do
    for _, name in ipairs(COMPOSE_FILES) do
      local p = vim.fs.joinpath(dir, name)

      if util.exists(p) then
        return p
      end
    end
  end
end

---Starts the compose services of a group and waits until they run. Must run inside async.run.
---@param root string
---@param group java-tools.run.Group
---@return boolean
local function compose_up(root, group)
  if not group.compose or #group.compose == 0 then
    return true
  end

  local file = M.compose_file(root, group)

  if not file then
    util.warn(('%s lists compose services, but there is no compose file'):format(group.name))
    return false
  end

  local cmd = { 'docker', 'compose', '-f', file, 'up', '-d', '--wait' }

  if not vim.list_contains(group.compose, '*') then
    vim.list_extend(cmd, group.compose)
  end

  util.notify('Starting ' .. table.concat(group.compose, ', '))

  local ok, res = pcall(async.await, vim.system, cmd, { text = true, cwd = vim.fs.dirname(file) })

  if not ok or res.code ~= 0 then
    util.error('docker compose up failed: ' .. vim.trim(ok and (res.stderr or '') or tostring(res)))
    return false
  end

  return true
end

---Resolves port conflicts by asking for another port. Must run inside async.run.
---@param group java-tools.run.Group
---@return boolean false when cancelled
local function settle_ports(group)
  local ui = require('java-tools.core.ui')
  local taken = {}

  for _, m in ipairs(group.members) do
    taken[M.port_of(m)] = true
  end

  for _, c in ipairs(M.conflicts(group)) do
    local suggested = next_free(c.port, taken)
    local answer =
      ui.input(('%s: port %d is taken by %s. Port'):format(c.member.name, c.port, c.by), tostring(suggested))
    local port = tonumber(answer or '')

    if not port then
      util.notify('Cancelled ' .. group.name)
      return false
    end

    c.member.port = port
    taken[port] = true
  end

  return true
end

---Starts a group: compose services first, then every member at once. Must run inside
---async.run, and returns once each member has started or failed to.
---@param root string Workspace folder the group is saved in.
---@param group java-tools.run.Group
---@return java-tools.run.App[]
function M.start(root, group)
  local process = require('java-tools.tools.run.process')

  if not require('java-tools.core.trust').permit(root, 'Starting ' .. group.name) then
    return {}
  end

  if #group.members == 0 or not settle_ports(group) or not compose_up(root, group) then
    return {}
  end

  -- Each member starts on its own, so one slow build doesn't hold the others back.
  local started = {} ---@type table<integer, java-tools.run.App|false>
  local left = #group.members

  async.await(function(done)
    for i, m in ipairs(group.members) do
      async.run(function()
        local cfg = M.config_of(m)
        cfg.main = cfg.main or M.main_class(m)
        started[i] = process.start(cfg, m.root, { quiet = true }) or false
        left = left - 1

        if left == 0 then
          done()
        end
      end)
    end
  end)

  local apps = {}

  for i = 1, #group.members do
    local app = started[i]

    if app then
      app.group = group.name
      table.insert(apps, app)
    end
  end

  if #apps > 0 then
    util.notify(('Started %s: %s'):format(
      group.name,
      table.concat(
        vim.tbl_map(function(a)
          return a.name
        end, apps),
        ', '
      )
    ))
    require('java-tools.tools.run.panel').open()
  end

  return apps
end

---Running apps of a group.
---@param name string
---@return java-tools.run.App[]
function M.apps(name)
  return vim.tbl_filter(function(a)
    return a.group == name and (a.status == 'running' or a.status == 'starting')
  end, require('java-tools.tools.run.process').list())
end

---Stops the running apps of a group.
---@param name string
function M.stop(name)
  for _, app in ipairs(M.apps(name)) do
    require('java-tools.tools.run.process').stop(app)
  end
end

return M
