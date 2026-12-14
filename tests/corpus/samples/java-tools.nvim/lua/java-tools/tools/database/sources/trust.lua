---@mod java-tools.tools.database.sources.trust trusting a datasource host
---
---@brief [[
---A datasource found in a project's files is the project's choice of server, not yours.
---Before the first connection to one whose host is not this machine, a docker compose
---service or a connection you saved, you are asked, with the host, port, database and
---user shown. A yes is kept per project and host in stdpath('state'), readable by you only.
---Without a UI nothing is trusted.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

M.FILE = vim.fs.joinpath(vim.fn.stdpath('state') --[[@as string]], 'java-tools', 'db-hosts.json')

local LOCAL = { ['localhost'] = true, ['127.0.0.1'] = true, ['::1'] = true }

-- Parameters that name the server, for drivers that take it from there.
local HOST_PARAMS = { host = true, pghost = true, servername = true, hostname = true, server = true }

---@class java-tools.db.Endpoint
---@field hosts string[] Every host the URL names.
---@field host? string The one shown: the first that is not local.
---@field port? string
---@field database? string
---@field user? string

---@param host string
---@return boolean
function M.is_local(host)
  return LOCAL[host:lower()] == true
end

---Host and port of one entry of an authority, like `db:5432`, `[::1]:5432` or `db\instance`.
---@param entry string
---@return string|nil host, string|nil port
local function host_port(entry)
  local v6, rest = entry:match('^%[([^%]]+)%](.*)$')

  if v6 then
    return v6, rest:match('^:(%d+)')
  end

  local host, port = entry:match('^([^:\\]+):?(%d*)')

  return host ~= '' and host or nil, port ~= '' and port or nil
end

---The hosts and the database a JDBC URL names. Embedded databases name none.
---@param url string
---@return string[] hosts, string[] ports, string|nil database
local function jdbc_hosts(url)
  local hosts, ports = {}, {}

  local function add(host, port)
    if host then
      table.insert(hosts, host)
      table.insert(ports, port or '')
    end
  end

  -- MySQL host lists: address=(host=db)(port=3306)
  for host in url:gmatch('%([Hh][Oo][Ss][Tt]%s*=%s*([^)%s]+)') do
    add(host)
  end

  for name, value in url:gmatch('[;?&](%w+)=([^;&]*)') do
    if HOST_PARAMS[name:lower()] and value ~= '' then
      add(host_port(value))
    end
  end

  local authority = url:match('//([^/?;]*)')

  if authority then
    for entry in authority:gsub('^.*@', ''):gmatch('[^,]+') do
      if not entry:find('[=()]') then
        add(host_port(entry))
      end
    end
  elseif vim.startswith(url, 'jdbc:oracle:') then
    -- Oracle's short form: thin:@host:1521:SID
    add(host_port(url:match('@([^/?;]+)') or ''))
  end

  local database = url:match('//[^/?;]*/([^?;]*)')
    or url:match('[;?&][Dd]atabase[Nn]ame=([^;&]*)')
    or url:match('[;?&][Dd]atabase=([^;&]*)')

  return hosts, ports, database ~= '' and database or nil
end

---Where a source connects.
---@param src java-tools.db.Source
---@return java-tools.db.Endpoint
function M.endpoint(src)
  if src.kind == 'redis' then
    return {
      hosts = { src.host or 'localhost' },
      host = src.host or 'localhost',
      port = tostring(src.port or 6379),
      database = tostring(src.db or 0),
      user = src.user,
    }
  end

  local hosts, ports, database = jdbc_hosts(src.url or '')
  local shown = 1

  for i, h in ipairs(hosts) do
    if not M.is_local(h) then
      shown = i
      break
    end
  end

  return {
    hosts = hosts,
    host = hosts[shown],
    port = ports[shown] ~= '' and ports[shown] or nil,
    database = database,
    user = src.user,
  }
end

---Hosts of a source that need an answer: not local, and not the name of a compose service.
---Service names are plain hostnames, so a dotted name never counts as one.
---@param src java-tools.db.Source
---@param services? table<string, boolean> Compose service names of the project.
---@return string[]
function M.foreign_hosts(src, services)
  local out = {}

  for _, host in ipairs(M.endpoint(src).hosts) do
    local service = services and services[host] and not host:find('.', 1, true)

    if not M.is_local(host) and not service then
      table.insert(out, host:lower())
    end
  end

  return out
end

---@return table<string, boolean>
local function load()
  return util.json(util.read_file(M.FILE)) or {}
end

---@param root string
---@param host string
---@return string
local function key(root, host)
  return root .. '|' .. host
end

---Whether a source may connect without asking: saved by the user, a compose service, or
---every foreign host already answered for this project.
---@param src java-tools.db.Source
---@return boolean
function M.trusted(src)
  if src.saved or src.compose then
    return true
  end

  local answers = load()

  for _, host in ipairs(M.foreign_hosts(src, src.services)) do
    if not answers[key(src.root or '', host)] then
      return false
    end
  end

  return true
end

---Calls back with whether the source may connect, asking once per project and host.
---@param src java-tools.db.Source
---@param cb fun(ok: boolean)
function M.check(src, cb)
  if M.trusted(src) then
    return cb(true)
  end

  local e = M.endpoint(src)

  if #vim.api.nvim_list_uis() == 0 then
    return cb(false)
  end

  local prompt = ('This project connects to %s:%s, database %s, user %s. Connect?'):format(
    e.host,
    e.port or '?',
    e.database or '-',
    e.user or '-'
  )

  vim.ui.select({ 'Connect', 'Cancel' }, { prompt = prompt }, function(choice)
    if choice ~= 'Connect' then
      return cb(false)
    end

    local answers = load()

    for _, host in ipairs(M.foreign_hosts(src, src.services)) do
      answers[key(src.root or '', host)] = true
    end

    util.write_file(M.FILE, vim.json.encode(answers), { private = true })
    cb(true)
  end)
end

---Every check before a connection: the URL carries no parameter that runs code, and the
---host was answered for. Calls back with an error message, or nil when it may connect.
---@param src java-tools.db.Source
---@param cb fun(err: string|nil)
function M.gate(src, cb)
  local unsafe = require('java-tools.tools.database.urlcheck').check(src)

  if unsafe then
    return cb(unsafe)
  end

  M.check(src, function(ok)
    cb(not ok and ('Connection to %s was not allowed'):format(src.name) or nil)
  end)
end

return M
