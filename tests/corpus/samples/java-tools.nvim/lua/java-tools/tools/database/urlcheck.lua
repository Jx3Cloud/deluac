---@mod java-tools.tools.database.urlcheck JDBC URL parameters that run code
---
---@brief [[
---A JDBC URL found in a project can carry driver parameters that load a class, run a
---script or read a file the moment the connection opens: H2's `INIT` and `RUNSCRIPT`,
---MySQL's `autoDeserialize` and `allowLoadLocalInfile`, PostgreSQL's `socketFactory`
---and `sslhostnameverifier`, and similar ones. A project is not trusted to set them.
---
---A connection the user typed and saved is trusted and not checked.
---@brief ]]

local M = {}

---Parameter names, lower case, that load a class, run a script or read a file. The one
---list every check uses.
---@type table<string, boolean>
M.DENY = {}

for _, name in ipairs {
  -- H2
  'init',
  'runscript',
  'authrealm',
  'trace_level_file',
  -- MySQL and MariaDB
  'autodeserialize',
  'allowloadlocalinfile',
  'allowurlinlocalinfile',
  'statementinterceptors',
  'queryinterceptors',
  'connectionlifecycleinterceptors',
  'exceptioninterceptors',
  'loadbalanceexceptionchecker',
  'serverconfigcachefactory',
  'propertiestransform',
  'clientinfoprovider',
  'authenticationplugins',
  'defaultauthenticationplugin',
  'useconfigs',
  'logger',
  'trustcertificatekeystoreurl',
  'clientcertificatekeystoreurl',
  -- PostgreSQL
  'socketfactory',
  'socketfactoryarg',
  'sslfactory',
  'sslfactoryarg',
  'sslhostnameverifier',
  'sslpasswordcallback',
  'loggerfile',
  'authenticationpluginclassname',
  'jaasapplicationname',
  -- SQL Server
  'socketfactoryclass',
  'socketfactoryconstructorarg',
  'jaasconfigurationname',
  'accesstokencallbackclass',
  -- DB2, and MariaDB's socket file
  'pluginname',
  'tracefile',
  'localsocket',
} do
  M.DENY[name] = true
end

---Parameter names of a URL, as written. Parameters follow `;` (H2, SQL Server), `?` and `&`,
---or sit in `(name=value)` (MySQL host lists), or follow the database after a `:` (DB2). A piece with
---no `=` still gives its first word, so `;RUNSCRIPT FROM 'x'` counts as `RUNSCRIPT`. `%XX` is
---decoded so an escaped name can't hide.
---@param url string
---@return string[]
function M.params(url)
  local decoded = url:gsub('%%(%x%x)', function(hex)
    return string.char(tonumber(hex, 16))
  end)
  local names = {}

  for token in decoded:gmatch('[^;?&()]+') do
    local name = token:match('^%s*([^=%s]+)')

    if name then
      table.insert(names, name)
    end

    -- DB2 puts the first one after the database: `jdbc:db2://h:50000/db:pluginName=x;`.
    local after = token:match('[:/]([^:/=%s]+)=')

    if after then
      table.insert(names, after)
    end
  end

  return names
end

---The first denied parameter of a URL, as written, or nil.
---@param url string
---@return string|nil
function M.denied(url)
  for _, name in ipairs(M.params(url)) do
    if M.DENY[name:lower()] then
      return name
    end
  end
end

---Why a source can't be connected, or nil. Saved connections are the user's own and pass.
---@param src java-tools.db.Source
---@return string|nil message
function M.check(src)
  if src.saved or not src.url then
    return nil
  end

  local name = M.denied(src.url)

  if name then
    return (
      '%s sets "%s" in its URL, which can run code or read files here. '
      .. 'Add it with :Java database add if you trust it.'
    ):format(src.name or 'This datasource', name)
  end
end

return M
