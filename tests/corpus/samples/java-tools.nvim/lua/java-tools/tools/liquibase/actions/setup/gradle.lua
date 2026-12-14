---@mod java-tools.tools.liquibase.actions.setup.gradle the plugin in a Gradle build script
---
---@brief [[
---Adds what the `org.liquibase.gradle` plugin needs to a build script, Groovy or
---Kotlin: Liquibase on the buildscript classpath (3.x applies the plugin through
---it), the plugin, `liquibaseRuntime` with Liquibase, picocli and the JDBC driver,
---and an `activities` block that points at the master changelog. The datasource
---url and username come from the project properties `liquibaseUrl` and
---`liquibaseUsername`, else from the `LIQUIBASE_COMMAND_*` environment variables. The
---script leaves the password out: Liquibase reads `LIQUIBASE_COMMAND_PASSWORD` itself,
---and as an argument the plugin would put it on the command line of the Liquibase
---process, where `ps` shows it.
---@brief ]]

local build = require('java-tools.tools.gradle.build')
local script = require('java-tools.tools.gradle.script')
local command = require('java-tools.tools.liquibase.actions.command')
local util = require('java-tools.core.util')

local M = {}

---@param s string
---@param kotlin boolean
---@return string
local function quote(s, kotlin)
  if kotlin then
    return '"' .. s:gsub('[\\"$]', '\\%0') .. '"'
  end

  return "'" .. s:gsub("[\\']", '\\%0') .. "'"
end

---@class java-tools.liquibase.GradleSetup
---@field plugin string plugin version
---@field core string Liquibase version
---@field runtime string[] `g:a:v` notations for liquibaseRuntime
---@field changelog string master changelog, relative to its resource folder
---@field resources string resource folder, relative to the project
---@field url? string default url, when the application properties have one
---@field username? string default username

---The `liquibase { }` block.
---@param kotlin boolean
---@param setup java-tools.liquibase.GradleSetup
---@return string[]
local function config_block(kotlin, setup)
  local function setting(name, variable, default)
    local read = ('setting(%s, %s)'):format(quote(name, kotlin), quote('LIQUIBASE_COMMAND_' .. variable, kotlin))

    if not default then
      return read
    end

    return kotlin and ('(%s ?: %s)'):format(read, quote(default, true))
      or ('%s ?: %s'):format(read, quote(default, false))
  end

  if kotlin then
    return {
      '',
      'fun setting(property: String, variable: String): String? = findProperty(property) as String? ?: '
        .. 'System.getenv(variable)',
      '',
      'liquibase {',
      '    activities.register("main") {',
      '        arguments = listOf(',
      '            "changelogFile" to ' .. quote(setup.changelog, true) .. ',',
      '            "searchPath" to "$projectDir/' .. setup.resources .. '",',
      '            "url" to ' .. setting('liquibaseUrl', 'URL', setup.url) .. ',',
      '            "username" to ' .. setting('liquibaseUsername', 'USERNAME', setup.username) .. ',',
      '        ).mapNotNull { (key, value) -> value?.let { key to it } }.toMap()',
      '    }',
      '    runList = "main"',
      '}',
    }
  end

  return {
    '',
    'def setting = { String property, String variable -> findProperty(property) ?: System.getenv(variable) }',
    '',
    'liquibase {',
    '    activities {',
    '        main {',
    '            arguments = [',
    '                changelogFile: ' .. quote(setup.changelog, false) .. ',',
    '                searchPath: "${projectDir}/' .. setup.resources .. '",',
    '                url: ' .. setting('liquibaseUrl', 'URL', setup.url) .. ',',
    '                username: ' .. setting('liquibaseUsername', 'USERNAME', setup.username) .. ',',
    '            ].findAll { it.value }',
    '        }',
    '    }',
    "    runList = 'main'",
    '}',
  }
end

---Line edits that set up the plugin in a build script. Parts the script already has
---are left alone.
---@param lines string[]
---@param kotlin boolean
---@param setup java-tools.liquibase.GradleSetup
---@return java-tools.pom.Edit[]|nil edits, string|nil why
function M.edits(lines, kotlin, setup)
  -- Plugin 3.x applies through Liquibase on the buildscript classpath.
  local edits, why = script.plugin_edits(lines, command.GRADLE_MARKER, setup.plugin, {
    kotlin = kotlin,
    classpath = 'org.liquibase:liquibase-core:' .. setup.core,
  })

  if not edits then
    return nil, why
  end

  local text = table.concat(lines, '\n')

  local function add(e)
    if e then
      table.insert(edits, e)
    end
  end

  local missing = {}

  for _, notation in ipairs(setup.runtime) do
    local ga = notation:match('^([^:]+:[^:]+)')

    if not text:find('liquibaseRuntime[^\n]*' .. util.pesc(ga)) then
      table.insert(missing, '    ' .. build.dep_line(kotlin, 'liquibaseRuntime', notation, false))
    end
  end

  local d_open, d_close = script.block(lines, 'dependencies')
  local tail = {}

  if #missing > 0 then
    if d_open and d_close and d_close > d_open then
      add { row = d_close, del = 0, lines = missing }
    else
      vim.list_extend(tail, { '', 'dependencies {' })
      vim.list_extend(tail, missing)
      table.insert(tail, '}')
    end
  end

  if not script.block(lines, 'liquibase') then
    vim.list_extend(tail, config_block(kotlin, setup))
  end

  if #tail > 0 then
    add { row = #lines, del = 0, lines = tail }
  end

  return edits
end

---The build script that should apply the plugin: the one that already mentions
---Liquibase, else the one with Spring Boot, else the first.
---@param root string
---@return string|nil
function M.script(root)
  local scripts = vim.tbl_filter(function(f)
    return vim.fs.basename(f):match('^build%.gradle') ~= nil
  end, require('java-tools.core.project').get(root).build_files)

  for _, needle in ipairs { 'liquibase', 'org.springframework.boot' } do
    for _, f in ipairs(scripts) do
      if (util.read_file(f) or ''):find(needle, 1, true) then
        return f
      end
    end
  end

  return scripts[1]
end

return M
