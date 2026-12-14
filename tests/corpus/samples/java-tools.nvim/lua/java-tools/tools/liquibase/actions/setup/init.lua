---@mod java-tools.tools.liquibase.actions.setup the Liquibase plugin
---
---@brief [[
---Adds the Liquibase build plugin to a project that lacks it: the Gradle plugin
---(|java-tools.tools.liquibase.actions.setup.gradle|) or the Maven one
---(|java-tools.tools.liquibase.actions.setup.maven|). Versions are the latest on
---Maven Central and the Gradle plugin portal, the JDBC driver is the one of the
---project's database. Neither build file gets a secret.
---@brief ]]

local command = require('java-tools.tools.liquibase.actions.command')
local edit = require('java-tools.tools.maven.edit')
local project = require('java-tools.core.project')
local schema_mod = require('java-tools.tools.flyway.schema')
local util = require('java-tools.core.util')

local M = {}

local PLUGIN_METADATA =
  'https://plugins.gradle.org/m2/org/liquibase/gradle/org.liquibase.gradle.gradle.plugin/maven-metadata.xml'

---JDBC driver coordinates by database.
local DRIVERS = {
  postgresql = { 'org.postgresql', 'postgresql' },
  mysql = { 'com.mysql', 'mysql-connector-j' },
  mariadb = { 'org.mariadb.jdbc', 'mariadb-java-client' },
  h2 = { 'com.h2database', 'h2' },
  hsqldb = { 'org.hsqldb', 'hsqldb' },
  oracle = { 'com.oracle.database.jdbc', 'ojdbc11' },
  sqlserver = { 'com.microsoft.sqlserver', 'mssql-jdbc' },
}

---Latest versions of coordinates from Maven Central, in order.
---@param coords string[][] `{ group, artifact }` each
---@param cb fun(versions: string[]|nil)
local function latest(coords, cb)
  local central = require('java-tools.tools.maven.central')
  local found = {}

  local function next_one(i)
    if i > #coords then
      return cb(found)
    end

    central.latest(coords[i][1], coords[i][2], function(v)
      if not v then
        return cb(nil)
      end

      found[i] = v
      next_one(i + 1)
    end)
  end

  next_one(1)
end

---The changelog, its resource folder and the datasource defaults of a project.
---@param root string
---@param build_file string
---@return { changelog: string, resources: string, url?: string, username?: string }
local function settings(root, build_file)
  local rel, search = command.classpath_master(root)
  local dir = vim.fs.dirname(build_file)
  local resources = search and search:sub(1, #dir + 1) == dir .. '/' and search:sub(#dir + 2) or 'src/main/resources'
  local ds = command.datasource(root)

  return {
    changelog = rel or 'db/changelog/db.changelog-master.yaml',
    resources = resources,
    url = ds.url,
    username = ds.username,
  }
end

---@param setup table
---@param fields table
---@return table
local function with(setup, fields)
  return vim.tbl_extend('force', setup, fields)
end

---@param root string
---@param cb fun(ok: boolean)
local function add_gradle(root, cb)
  local gradle = require('java-tools.tools.liquibase.actions.setup.gradle')
  local script = gradle.script(root)

  if not script then
    util.error('No Gradle build script here')
    return cb(false)
  end

  local coords =
    { { 'org.liquibase', 'liquibase-core' }, { 'info.picocli', 'picocli' }, DRIVERS[schema_mod.dialect(root)] }

  latest(coords, function(versions)
    util.http(PLUGIN_METADATA, function(body)
      local plugin = body and body:match('<release>([^<]+)</release>')

      if not versions or not plugin then
        util.error('Could not look up the Liquibase versions')
        return cb(false)
      end

      local runtime = {}

      for i, c in ipairs(coords) do
        table.insert(runtime, ('%s:%s:%s'):format(c[1], c[2], versions[i]))
      end

      local edits, why = gradle.edits(
        edit.lines(script),
        script:match('%.kts$') ~= nil,
        with(settings(root, script), { plugin = plugin, core = versions[1], runtime = runtime })
      )

      if not edits then
        util.error(why --[[@as string]])
        return cb(false)
      end

      edit.apply(script, edits)
      cb(true)
    end)
  end)
end

---@param root string
---@param cb fun(ok: boolean)
local function add_maven(root, cb)
  local pom_file = vim.fs.joinpath(root, 'pom.xml')
  local boot = project.get(root).spring_boot ~= nil
  local coords = { DRIVERS[schema_mod.dialect(root)] }

  if not boot then
    table.insert(coords, { 'org.liquibase', 'liquibase-maven-plugin' })
  end

  latest(coords, function(versions)
    if not versions then
      util.error('Could not look up the Liquibase versions')
      return cb(false)
    end

    local d = coords[1]
    -- Spring Boot's parent keeps the liquibase.version property.
    local edits, why = require('java-tools.tools.liquibase.actions.setup.maven').edits(
      edit.text(pom_file),
      with(settings(root, pom_file), {
        version = boot and '${liquibase.version}' or versions[2],
        driver = ('%s:%s:%s'):format(d[1], d[2], versions[1]),
      })
    )

    if not edits then
      util.error(why --[[@as string]])
      return cb(false)
    end

    edit.apply(pom_file, edits)
    cb(true)
  end)
end

---Adds the plugin and its configuration to the project's build.
---@param root string
---@param cb? fun(ok: boolean)
function M.add(root, cb)
  cb = cb or function() end
  local build = project.get(root).build

  if build == 'maven' then
    add_maven(root, cb)
  elseif build == 'gradle' then
    add_gradle(root, cb)
  else
    util.error('No Maven or Gradle build here')
    cb(false)
  end
end

return M
