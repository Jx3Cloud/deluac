---@mod java-tools.tools.database.sources.spring datasources of Spring properties
---
---@brief [[
---Reads spring.datasource.*, spring.r2dbc.* and spring.data.redis.* of one set of resolved
---properties, and lists the profiles of a resources folder.
---@brief ]]

local props = require('java-tools.tools.database.props')
local urls = require('java-tools.tools.database.sources.urls')

local M = {}

---A credential, or nil while it is still a `${NAME}` placeholder nothing defined. It is never
---sent as the literal text.
---@param value string|nil
---@return string|nil
local function resolved(value)
  return value and not value:find('${', 1, true) and value or nil
end

---Datasources in one resolved set of Spring properties.
---@param p table<string, string>
---@param label string
---@return java-tools.db.Source[]
function M.from_props(p, label)
  local out = {}
  local url = p['spring.datasource.url'] or p['spring.datasource.jdbc-url'] or p['spring.datasource.hikari.jdbc-url']

  if not url and p['spring.r2dbc.url'] then
    url = urls.r2dbc_to_jdbc(p['spring.r2dbc.url'])
  end

  if url and not url:find('${', 1, true) then
    local src = {
      kind = 'jdbc',
      url = url,
      user = resolved(p['spring.datasource.username'] or p['spring.r2dbc.username']),
      password = resolved(p['spring.datasource.password'] or p['spring.r2dbc.password']),
      driver = p['spring.datasource.driver-class-name'] or p['spring.datasource.driverClassName'],
      origin = label,
    }

    if url:match('^jdbc:h2:mem:') then
      src.note = 'In-memory H2 lives inside the running app. `:Java database h2` makes the app '
        .. 'serve it over TCP for the dev profile, or opens its H2 console.'
      src.h2 = {
        db = url:match('^jdbc:h2:mem:([^;]*)'),
        console = p['spring.h2.console.enabled'] == 'true',
        console_path = p['spring.h2.console.path'] or '/h2-console',
        port = tonumber(p['server.port']) or 8080,
      }
    end

    local d = urls.driver_for(url)
    src.name = (d and d.name or 'JDBC') .. ' ' .. urls.short_name(url)
    table.insert(out, src)
  end

  local rhost = p['spring.data.redis.host'] or p['spring.redis.host']
  local rurl = p['spring.data.redis.url'] or p['spring.redis.url']

  if rhost or rurl then
    local r = rurl and urls.parse_redis_url(rurl) or {}
    table.insert(out, {
      kind = 'redis',
      host = r.host or rhost,
      port = r.port or tonumber(p['spring.data.redis.port'] or p['spring.redis.port']) or 6379,
      user = resolved(r.user or p['spring.data.redis.username'] or p['spring.redis.username']),
      password = resolved(r.password or p['spring.data.redis.password'] or p['spring.redis.password']),
      db = r.db or tonumber(p['spring.data.redis.database'] or p['spring.redis.database']) or 0,
      name = 'Redis '
        .. (r.host or rhost)
        .. ':'
        .. (r.port or p['spring.data.redis.port'] or p['spring.redis.port'] or 6379),
      origin = label,
    })
  end

  return out
end

---Profiles that have their own file or YAML document in a resources folder.
---@param dir string
---@return string[]
function M.profiles(dir)
  local found = {}

  for name in vim.fs.dir(dir) do
    local p = name:match('^application%-(.+)%.properties$') or name:match('^application%-(.+)%.ya?ml$')

    if p then
      found[p] = true
    end
  end

  for _, ext in ipairs { 'yml', 'yaml' } do
    local fd = io.open(dir .. '/application.' .. ext, 'rb')

    if fd then
      for _, doc in ipairs(props.parse_yaml(fd:read('*a'))) do
        local p = doc['spring.config.activate.on-profile'] or doc['spring.profiles']

        if p then
          for one in p:gmatch('[^,%s!]+') do
            found[one] = true
          end
        end
      end

      fd:close()
    end
  end

  local list = vim.tbl_keys(found)
  table.sort(list)

  return list
end

return M
