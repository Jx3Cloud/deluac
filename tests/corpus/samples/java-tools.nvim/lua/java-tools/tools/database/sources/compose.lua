---@mod java-tools.tools.database.sources.compose datasources of compose files
---
---@brief [[
---Reads database services of compose.yaml the way spring-boot-docker-compose
---connects to them: the image tells the database, the environment gives the
---credentials and the published port gives where to connect.
---@brief ]]

local M = {}

---Host port of a compose `ports` entry for a container port.
---@param service table<string, string> flattened service keys
---@param container integer
---@return integer|nil
local function host_port(service, container)
  for i = 0, 20 do
    local short = service['ports[' .. i .. ']']
    local target = tonumber(service['ports[' .. i .. '].target'])

    if short then
      -- "3306", "5433:5432", "127.0.0.1:5433:5432", "5432/tcp"
      local parts = vim.split((short:gsub('/%a+$', '')), ':', { plain = true })

      if tonumber(parts[#parts]) == container then
        return #parts >= 2 and tonumber(parts[#parts - 1]) or nil
      end
    elseif target == container then
      return tonumber(service['ports[' .. i .. '].published'])
    elseif not short and not target then
      break
    end
  end
end

---Environment of a compose service, map or list form.
---@param service table<string, string>
---@param resolve fun(s: string): string
---@return table<string, string>
local function service_env(service, resolve)
  local env = {}

  for k, v in pairs(service) do
    local name = k:match('^environment%.(.+)$')

    if name then
      env[name] = resolve(v)
    end

    if k:match('^environment%[%d+%]$') then
      local ek, ev = v:match('^([^=]+)=(.*)$')

      if ek then
        env[ek] = resolve(ev)
      end
    end
  end

  return env
end

---Resolves compose `${VAR}`, `${VAR:-default}` and `${VAR-default}`.
---@param s string
---@param env table<string, string>
---@return string
function M.compose_interpolate(s, env)
  return (
    s:gsub('%$%{([%w_]+)(:?%-?)([^}]*)%}', function(name, op, default)
      local v = env[name]

      if op == ':-' then
        return (v and v ~= '') and v or default
      elseif op == '-' then
        return v or default
      end

      return v or ''
    end):gsub('%$([%w_]+)', function(name)
      return env[name] or ''
    end)
  )
end

local IMAGES = {
  {
    match = 'postgres',
    port = 5432,
    make = function(env, port)
      local user = env.POSTGRES_USER or 'postgres'
      return {
        url = ('jdbc:postgresql://localhost:%d/%s'):format(port, env.POSTGRES_DB or user),
        user = user,
        password = env.POSTGRES_PASSWORD,
      }
    end,
  },
  {
    match = 'mariadb',
    port = 3306,
    make = function(env, port)
      local user = env.MARIADB_USER or env.MYSQL_USER
      return {
        url = ('jdbc:mariadb://localhost:%d/%s'):format(port, env.MARIADB_DATABASE or env.MYSQL_DATABASE or ''),
        user = user or 'root',
        password = user and (env.MARIADB_PASSWORD or env.MYSQL_PASSWORD)
          or env.MARIADB_ROOT_PASSWORD
          or env.MYSQL_ROOT_PASSWORD,
      }
    end,
  },
  {
    match = 'mysql',
    port = 3306,
    make = function(env, port)
      local user = env.MYSQL_USER
      return {
        url = ('jdbc:mysql://localhost:%d/%s'):format(port, env.MYSQL_DATABASE or ''),
        user = user or 'root',
        password = user and env.MYSQL_PASSWORD or env.MYSQL_ROOT_PASSWORD,
      }
    end,
  },
  {
    match = 'mssql',
    port = 1433,
    make = function(env, port)
      return {
        url = ('jdbc:sqlserver://localhost:%d;encrypt=false;trustServerCertificate=true'):format(port),
        user = 'sa',
        password = env.MSSQL_SA_PASSWORD or env.SA_PASSWORD,
      }
    end,
  },
  {
    match = 'oracle',
    port = 1521,
    make = function(env, port)
      local db = env.ORACLE_DATABASE or 'FREEPDB1'
      return {
        url = ('jdbc:oracle:thin:@localhost:%d/%s'):format(port, db),
        user = env.APP_USER or 'system',
        password = env.APP_USER and env.APP_USER_PASSWORD or env.ORACLE_PASSWORD,
      }
    end,
  },
  { match = 'redis', port = 6379, redis = true },
  { match = 'valkey', port = 6379, redis = true },
}

---Names of the services of a parsed compose file.
---@param doc table<string, string> flattened compose.yaml
---@return table<string, boolean>
function M.services(doc)
  local services = {}

  for k in pairs(doc) do
    local name = k:match('^services%.([^.%[]+)')

    if name then
      services[name] = true
    end
  end

  return services
end

---Datasources of a parsed compose file.
---@param doc table<string, string> flattened compose.yaml
---@param env table<string, string> the project's environment, see `sources.env`
---@param label string
---@return java-tools.db.Source[]
function M.from_compose(doc, env, label)
  local out = {}
  local names = vim.tbl_keys(M.services(doc))
  table.sort(names)

  local function resolve(s)
    return M.compose_interpolate(s, env)
  end

  for _, name in ipairs(names) do
    local svc = {}
    local prefix = 'services.' .. name .. '.'

    for k, v in pairs(doc) do
      if vim.startswith(k, prefix) then
        svc[k:sub(#prefix + 1)] = v
      end
    end

    local image = resolve(svc.image or ''):lower()
    -- The image name, without registry and tag.
    local base = image:gsub(':[^/]*$', ''):match('([^/]+)$') or image

    for _, kind in ipairs(IMAGES) do
      if base:find(kind.match, 1, true) or (kind.match == 'mssql' and image:find('mssql', 1, true)) then
        local port = host_port(svc, kind.port)
        local senv = service_env(svc, resolve)
        local src

        if kind.redis then
          src = {
            kind = 'redis',
            host = 'localhost',
            port = port or kind.port,
            password = senv.REDIS_PASSWORD,
            db = 0,
          }
          src.name = ('Redis compose:%s'):format(name)
        else
          src = kind.make(senv, port or kind.port)
          src.kind = 'jdbc'
          local d = require('java-tools.tools.database.sources').driver_for(src.url)
          src.name = ('%s compose:%s'):format(d and d.name or 'JDBC', name)
        end

        src.origin = label .. ' service ' .. name
        src.compose = true

        if not port then
          src.note = ('%s publishes no fixed host port for %d, so %d is a guess'):format(name, kind.port, kind.port)
        end

        table.insert(out, src)
        break
      end
    end
  end

  return out
end

---Reads KEY=VALUE lines of a .env file.
---@param text string|nil
---@return table<string, string>
function M.parse_dotenv(text)
  local env = {}

  for line in (text or ''):gmatch('[^\r\n]+') do
    local k, v = line:match('^%s*export%s+([%w_.]+)%s*=%s*(.*)$')

    if not k then
      k, v = line:match('^%s*([%w_.]+)%s*=%s*(.*)$')
    end

    if k and not line:match('^%s*#') then
      env[k] = v:gsub('^"(.*)"$', '%1'):gsub("^'(.*)'$", '%1')
    end
  end

  return env
end

return M
