---@mod java-tools.tools.database.sources.urls JDBC and Redis URLs
---
---@brief [[
---JDBC drivers by URL prefix, short names of URLs and the conversion of R2DBC and Redis URLs.
---@brief ]]

local M = {}

---JDBC URL prefix to driver class and Maven coordinates.
M.DRIVERS = {
  { prefix = 'jdbc:h2:', class = 'org.h2.Driver', artifacts = { 'com.h2database:h2' }, name = 'H2' },
  {
    prefix = 'jdbc:postgresql:',
    class = 'org.postgresql.Driver',
    artifacts = { 'org.postgresql:postgresql' },
    name = 'PostgreSQL',
  },
  {
    prefix = 'jdbc:mysql:',
    class = 'com.mysql.cj.jdbc.Driver',
    artifacts = { 'com.mysql:mysql-connector-j', 'mysql:mysql-connector-java' },
    name = 'MySQL',
  },
  {
    prefix = 'jdbc:mariadb:',
    class = 'org.mariadb.jdbc.Driver',
    artifacts = { 'org.mariadb.jdbc:mariadb-java-client' },
    name = 'MariaDB',
  },
  {
    prefix = 'jdbc:sqlserver:',
    class = 'com.microsoft.sqlserver.jdbc.SQLServerDriver',
    artifacts = { 'com.microsoft.sqlserver:mssql-jdbc' },
    name = 'SQL Server',
  },
  {
    prefix = 'jdbc:oracle:',
    class = 'oracle.jdbc.OracleDriver',
    artifacts = {
      'com.oracle.database.jdbc:ojdbc11',
      'com.oracle.database.jdbc:ojdbc17',
      'com.oracle.database.jdbc:ojdbc8',
    },
    name = 'Oracle',
  },
  { prefix = 'jdbc:sqlite:', class = 'org.sqlite.JDBC', artifacts = { 'org.xerial:sqlite-jdbc' }, name = 'SQLite' },
  {
    prefix = 'jdbc:hsqldb:',
    class = 'org.hsqldb.jdbc.JDBCDriver',
    artifacts = { 'org.hsqldb:hsqldb' },
    name = 'HSQLDB',
  },
  {
    prefix = 'jdbc:derby:',
    class = 'org.apache.derby.jdbc.EmbeddedDriver',
    artifacts = { 'org.apache.derby:derby', 'org.apache.derby:derbytools', 'org.apache.derby:derbyshared' },
    name = 'Derby',
  },
}

---Short name of a JDBC URL: host and database, or the file name of a file database.
---@param url string
---@return string
function M.short_name(url)
  local rest = url:match('^jdbc:[^:]+:(.*)$') or url
  rest = rest:gsub('^thin:@', ''):gsub('^file:', ''):gsub('^tcp:', '')
  local hostpart = rest:match('^//([^?;]+)')

  if hostpart then
    return hostpart
  end

  rest = rest:gsub('[?;].*$', '')

  -- A path: keep the file name.
  if rest:find('/', 1, true) then
    return vim.fs.basename(rest)
  end

  return rest
end

---@param url string
---@return table|nil
function M.driver_for(url)
  for _, d in ipairs(M.DRIVERS) do
    if vim.startswith(url, d.prefix) then
      return d
    end
  end
end

---`r2dbc:postgresql://h:5432/db?x` to `jdbc:postgresql://h:5432/db?x`.
---@param url string
---@return string|nil
function M.r2dbc_to_jdbc(url)
  local driver, rest = url:match('^r2dbc:([%w]+):(.*)$')

  if not driver then
    return nil
  end

  if driver == 'pool' then
    return M.r2dbc_to_jdbc('r2dbc:' .. rest)
  end

  if driver == 'mssql' then
    driver = 'sqlserver'
  end

  return 'jdbc:' .. driver .. ':' .. rest
end

---Parses `redis://user:pass@host:port/db` and `rediss://`.
---@param url string
---@return { host: string, port: integer, password?: string, user?: string, db?: integer }|nil
function M.parse_redis_url(url)
  local rest = url:match('^rediss?://(.*)$')

  if not rest then
    return nil
  end

  local hostport, db = rest:match('^([^/]*)/?(%d*)')
  local auth

  -- Credentials end at the last @ before the path.
  local at = hostport:match('^.*()@')

  if at then
    auth = hostport:sub(1, at - 1)
    hostport = hostport:sub(at + 1)
  end

  local user, password

  if auth and auth ~= '' then
    local u, p = auth:match('^([^:]*):(.*)$')

    if u then
      user, password = u ~= '' and u or nil, p
    else
      password = auth
    end
  end

  local host, port = hostport:match('^(.-):(%d+)$')

  return {
    host = host or hostport,
    port = tonumber(port) or 6379,
    user = user,
    password = password,
    db = tonumber(db),
  }
end

return M
