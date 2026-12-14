---@mod java-tools.tools.flyway.schema.dialect database dialect
---
---@brief [[
---Which database a project talks to, from its datasource url and its JDBC drivers.
---@brief ]]

local config = require('java-tools.tools.flyway.schema.config')

local M = {}

local dialects = {} ---@type table<string, string>

---The database a project talks to: postgresql, mysql, mariadb, h2, oracle, sqlserver or hsqldb.
---Read from spring.datasource.url, then from the JDBC driver among the dependencies.
---@param root string
---@return string
function M.dialect(root)
  local project = require('java-tools.core.project').get(root)
  local key = root .. project.stamp

  if dialects[key] then
    return dialects[key]
  end

  local url = config.app_property(root, 'spring.datasource.url') or ''
  local text = project.text:lower()
  local found = 'postgresql'

  for _, d in ipairs { 'postgresql', 'mysql', 'mariadb', 'oracle', 'sqlserver', 'h2', 'hsqldb' } do
    if url:find('jdbc:' .. d, 1, true) then
      dialects[key] = d
      return d
    end
  end

  if text:find('postgresql', 1, true) then
    found = 'postgresql'
  elseif text:find('mysql', 1, true) then
    found = 'mysql'
  elseif text:find('mariadb', 1, true) then
    found = 'mariadb'
  elseif text:find('ojdbc', 1, true) then
    found = 'oracle'
  elseif text:find('mssql', 1, true) then
    found = 'sqlserver'
  elseif text:find('com.h2database', 1, true) or text:find('<artifactid>h2</artifactid>', 1, true) then
    found = 'h2'
  end

  dialects[key] = found

  return found
end

---Every database the project runs against: the main one, plus the embedded database
---that @DataJpaTest swaps in when H2, HSQLDB or Derby is on the classpath.
---@param root string
---@return string[]
function M.dialects(root)
  local main = M.dialect(root)
  local list = { main }
  local text = require('java-tools.core.project').get(root).text:lower()

  local embedded = (text:find('com.h2database', 1, true) or text:find('<artifactid>h2</artifactid>', 1, true)) and 'h2'
    or (text:find('hsqldb', 1, true) and 'hsqldb')

  if embedded and embedded ~= main then
    table.insert(list, embedded)
  end

  return list
end

return M
