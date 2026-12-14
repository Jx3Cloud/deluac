---@mod java-tools.tools.liquibase.actions.command the build command for a Liquibase goal
---
---@brief [[
---One goal list for Maven and Gradle. Both get the datasource of the application
---properties and the master changelog as Liquibase's search path sees it, so the
---build file only has to declare the plugin. The Gradle plugin takes arguments as
---`-Pliquibase<Name>` properties. Its 2.x releases name the changelog
---`changeLogFile` and take the count of a rollback as the command value, 3.x makes
---both plain arguments.
---@brief ]]

local changelog = require('java-tools.tools.liquibase.changelog')
local project = require('java-tools.core.project')
local schema_mod = require('java-tools.tools.flyway.schema')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

M.MAVEN_MARKER = 'liquibase-maven-plugin'
M.GRADLE_MARKER = 'org.liquibase.gradle'

---Goal names by build tool.
---@type table<string, { maven: string, gradle: string }>
M.GOALS = {
  update = { maven = 'update', gradle = 'update' },
  status = { maven = 'status', gradle = 'status' },
  validate = { maven = 'validate', gradle = 'validate' },
  history = { maven = 'history', gradle = 'history' },
  updateSQL = { maven = 'updateSQL', gradle = 'updateSql' },
  rollbackCount = { maven = 'rollback', gradle = 'rollbackCount' },
  clearCheckSums = { maven = 'clearCheckSums', gradle = 'clearChecksums' },
}

local PLUGIN_VERSION = {
  'org%.liquibase%.gradle["\']%)?%s*version%s*["\']([%d.]+)',
  'org%.liquibase%.gradle["\']%s*,%s*version%s*=%s*["\']([%d.]+)',
  'liquibase%-gradle%-plugin:([%d.]+)',
}

---Major version of the Gradle plugin the build declares: 3 when it can't tell.
---@param root string
---@return integer
function M.gradle_plugin_major(root)
  local text = project.get(root).text

  for _, pattern in ipairs(PLUGIN_VERSION) do
    local major = version.major(text:match(pattern))

    if major then
      return major
    end
  end

  return 3
end

---The master changelog as Liquibase's search path sees it: relative to its resource root.
---@param root string
---@return string|nil rel, string|nil search
function M.classpath_master(root)
  local m = changelog.master(root)

  if not m then
    return nil
  end

  for _, kind in ipairs { 'resources', 'test-resources' } do
    for _, dir in ipairs(project.source_dirs(root, kind)) do
      if m:sub(1, #dir + 1) == dir .. '/' then
        return m:sub(#dir + 2), dir
      end
    end
  end

  return m, vim.fs.dirname(m)
end

---The datasource settings of the application properties, by Liquibase argument name.
---@param root string
---@return { url?: string, username?: string, password?: string }
function M.datasource(root)
  local function prop(liquibase_key, spring_key)
    local v = schema_mod.app_property(root, liquibase_key) or schema_mod.app_property(root, spring_key)
    return v and not v:find('${', 1, true) and v or nil
  end

  return {
    url = prop('spring.liquibase.url', 'spring.datasource.url'),
    username = prop('spring.liquibase.user', 'spring.datasource.username'),
    password = prop('spring.liquibase.password', 'spring.datasource.password'),
  }
end

---The master changelog arguments: the file and the folder it is found in.
---@param root string
---@return table<string, string>
local function changelog_args(root)
  local rel, search = M.classpath_master(root)

  return { changelogFile = rel, searchPath = search }
end

---Where a goal runs: the module that declares the plugin, the root otherwise.
---@param root string
---@return (java-tools.flyway.Target|{ declared: boolean })|nil
function M.target(root)
  local p = project.get(root)
  local target = require('java-tools.tools.flyway.goals').plugin_target(root, M.MAVEN_MARKER, M.GRADLE_MARKER)

  if target then
    target = vim.deepcopy(target)
    target.declared = p.text:find(p.build == 'maven' and M.MAVEN_MARKER or M.GRADLE_MARKER, 1, true) ~= nil
  end

  return target
end

---Maven and the 2.x Gradle plugin spell the changelog argument `changeLogFile`.
---@param args table<string, string>
local function camel_case_changelog(args)
  args.changeLogFile, args.changelogFile = args.changelogFile, nil
end

---Keeps the datasource out of the arguments, where `ps` shows them: the Maven plugin
---reads a properties file, found through the search path. It sits in a private folder
---that `cleanup` removes.
---@param args table<string, string>
---@param settings table<string, string>
---@return fun() cleanup
local function properties_file(args, settings)
  local dir = vim.fn.tempname()
  vim.fn.mkdir(dir, 'p', tonumber('700', 8))

  local lines = {}

  for _, k in ipairs { 'url', 'username', 'password' } do
    if settings[k] then
      table.insert(lines, k .. '=' .. settings[k])
    end
  end

  vim.fn.writefile(lines, vim.fs.joinpath(dir, 'jt.properties'))
  args.propertyFile = 'jt.properties'
  args.searchPath = (args.searchPath and (args.searchPath .. ',') or '') .. dir

  return function()
    vim.fn.delete(dir, 'rf')
  end
end

---The Maven arguments of a goal.
---@param target java-tools.flyway.Target
---@param goal string
---@param count integer
---@param args table<string, string>
---@param settings table<string, string>
---@return string[] cmd, fun() cleanup
local function maven(target, goal, count, args, settings)
  local out = vim.list_slice(target.cmd)
  local cleanup = next(settings) and properties_file(args, settings) or function() end

  if target.module then
    vim.list_extend(out, { '-pl', target.module })
  end

  table.insert(out, 'liquibase:' .. M.GOALS[goal].maven)
  camel_case_changelog(args)

  local names = vim.tbl_keys(args)
  table.sort(names)

  for _, k in ipairs(names) do
    table.insert(out, ('-Dliquibase.%s=%s'):format(k, args[k]))
  end

  if goal == 'status' then
    table.insert(out, '-Dliquibase.verbose=true')
  elseif goal == 'rollbackCount' then
    table.insert(out, '-Dliquibase.rollbackCount=' .. count)
  end

  return out, cleanup
end

---The Gradle arguments of a goal.
---@param root string
---@param target java-tools.flyway.Target
---@param goal string
---@param count integer
---@param args table<string, string>
---@return string[]
local function gradle(root, target, goal, count, args)
  local legacy = M.gradle_plugin_major(root) < 3
  local task = M.GOALS[goal].gradle
  local out = vim.list_slice(target.cmd)
  vim.list_extend(out, { '--console=plain', target.module and (target.module .. ':' .. task) or task })

  if legacy then
    camel_case_changelog(args)
  end

  local names = vim.tbl_keys(args)
  table.sort(names)

  for _, k in ipairs(names) do
    table.insert(out, ('-Pliquibase%s=%s'):format(util.upper_first(k), args[k]))
  end

  if goal == 'rollbackCount' then
    table.insert(out, legacy and ('-PliquibaseCommandValue=' .. count) or ('-PliquibaseCount=' .. count))
  end

  return out
end

---The command that runs a Liquibase goal in the module that declares the plugin. The
---datasource of the application properties goes to the run through the environment
---(Gradle) or a private properties file (Maven), never through the arguments.
---@param root string
---@param goal string a key of `GOALS`
---@param count? integer For rollbackCount.
---@return string[]|nil cmd, table<string, string>|nil env, fun()|nil cleanup Call `cleanup` after the run.
function M.build(root, goal, count)
  local target = M.target(root)

  if not target then
    return nil
  end

  local args, settings = changelog_args(root), M.datasource(root)

  if target.build == 'maven' then
    local cmd, cleanup = maven(target, goal, count or 1, args, settings)

    return cmd, nil, cleanup
  end

  local env = {}

  for k, v in pairs(settings) do
    env['LIQUIBASE_COMMAND_' .. k:upper()] = v
  end

  return gradle(root, target, goal, count or 1, args), env, function() end
end

return M
