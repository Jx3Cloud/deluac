---@mod java-tools.tools.jpa.console.hibernate the Hibernate helper
---
---@brief [[
---Runs JPQL through Hibernate itself, in a helper JVM of at most 256 MB that shares the
---line protocol of the JDBC helper. It boots a SessionFactory from the project's compiled
---entities on its runtime classpath, against the datasource the database tool resolved,
---and only validates the schema. Queries run read-only in a transaction that is rolled back.
---@brief ]]

local helper = require('java-tools.tools.database.helper')
local jdbc = require('java-tools.tools.database.jdbc')

local M = {}

---@type java-tools.db.HelperSpec
M.SPEC = {
  suffix = '#jpql',
  sources = {
    helper.DEFAULT.sources[1],
    vim.fs.joinpath(vim.fs.dirname(debug.getinfo(1, 'S').source:sub(2)), 'JavaToolsJpql.java'),
  },
  main = 'JavaToolsJpql',
  flags = { '-Xmx256m' },
  compile_classpath = true,
}

---Whether Hibernate is among the jars.
---@param jars string[]
---@return boolean
function M.present(jars)
  for _, jar in ipairs(jars) do
    if vim.fs.basename(jar):find('^hibernate%-core') then
      return true
    end
  end

  return false
end

---@param root string
---@param src java-tools.db.Source
---@return string
local function key(root, src)
  return root .. '|' .. src.id
end

---Runs a query and calls back with the helper's answer: rows, generated SQL and timing.
---@param root string
---@param src java-tools.db.Source
---@param cp java-tools.jpa.Classpath
---@param query { jpql: string, params: table[], max: integer }
---@param cb fun(res: table)
function M.run(root, src, cp, query, cb)
  if not M.present(cp.all) then
    return cb { ok = false, error = 'Hibernate is not on the runtime classpath of this project' }
  end

  jdbc.ensure(root, cp.all, function(proc, err)
    if not proc then
      return cb { ok = false, error = err }
    end

    local password = src.password or require('java-tools.tools.database.sources').session_passwords[src.id]

    jdbc.send(jdbc.key(root, M.SPEC), {
      op = 'run',
      key = key(root, src),
      url = src.url,
      user = src.user,
      password = password,
      driver = src.driver,
      classes = cp.classes,
      jpql = query.jpql,
      params = query.params,
      max = query.max,
    }, cb)
  end, M.SPEC)
end

---Stops the helper of a project.
---@param root string
function M.stop(root)
  jdbc.stop(jdbc.key(root, M.SPEC))
end

return M
