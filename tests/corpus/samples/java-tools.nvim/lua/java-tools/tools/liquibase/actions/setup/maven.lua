---@mod java-tools.tools.liquibase.actions.setup.maven the plugin in a pom
---
---@brief [[
---Adds `liquibase-maven-plugin` to `build/plugins`, with the JDBC driver as its
---dependency and a configuration that points at the master changelog. The password
---and any missing url come from `LIQUIBASE_COMMAND_*` environment variables, so the
---pom holds no secret.
---@brief ]]

local pom = require('java-tools.tools.maven.pom')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.liquibase.MavenSetup
---@field version string plugin version, or a property reference like `${liquibase.version}`
---@field driver string `g:a:v` of the JDBC driver
---@field changelog string master changelog, relative to its resource folder
---@field resources string resource folder, relative to the project
---@field url? string
---@field username? string

---@param text string
---@param pos integer
---@return string
local function indent_at(text, pos)
  local line_start = text:sub(1, pos):match('.*\n()') or 1

  return text:match('^[ \t]*', line_start)
end

---The `<plugin>` element.
---@param setup java-tools.liquibase.MavenSetup
---@param unit string one indent level
---@return string[]
local function plugin_block(setup, unit)
  local u, uu, uuu = unit, unit .. unit, unit .. unit .. unit
  local g, a, v = setup.driver:match('^([^:]+):([^:]+):(.+)$')
  local out = {
    '<plugin>',
    u .. '<groupId>org.liquibase</groupId>',
    u .. '<artifactId>liquibase-maven-plugin</artifactId>',
    u .. '<version>' .. setup.version .. '</version>',
    u .. '<configuration>',
    uu .. '<password>${env.LIQUIBASE_COMMAND_PASSWORD}</password>',
    u .. '</configuration>',
    u .. '<dependencies>',
    uu .. '<dependency>',
    uuu .. '<groupId>' .. g .. '</groupId>',
    uuu .. '<artifactId>' .. a .. '</artifactId>',
    uuu .. '<version>' .. v .. '</version>',
    uu .. '</dependency>',
    u .. '</dependencies>',
    '</plugin>',
  }

  return out
end

---The `liquibase.*` project properties the plugin takes as defaults.
---@param setup java-tools.liquibase.MavenSetup
---@param unit string
---@return string[]
local function property_lines(setup, unit)
  local out = {
    unit .. '<liquibase.changeLogFile>' .. setup.changelog .. '</liquibase.changeLogFile>',
    unit .. '<liquibase.searchPath>${project.basedir}/' .. setup.resources .. '</liquibase.searchPath>',
  }

  if setup.url then
    table.insert(out, unit .. '<liquibase.url>' .. setup.url .. '</liquibase.url>')
  end

  if setup.username then
    table.insert(out, unit .. '<liquibase.username>' .. setup.username .. '</liquibase.username>')
  end

  return out
end

---@param block string[]
---@param indent string
---@return string[]
local function indented(block, indent)
  return vim.tbl_map(function(l)
    return indent .. l
  end, block)
end

---Line edits that add the plugin to a pom.
---@param text string
---@param setup java-tools.liquibase.MavenSetup
---@return java-tools.pom.Edit[]|nil edits, string|nil why
function M.edits(text, setup)
  local info = pom.read(text)

  if not info.project then
    return nil, 'no <project> in the pom'
  end

  local unit = pom.indent_unit(text)
  local build = pom.child(info.project, 'build')
  local plugins = build and pom.child(build, 'plugins')
  local properties = pom.child(info.project, 'properties')
  local edits = {}
  local at_end = {}

  if properties and properties.close_s then
    table.insert(
      edits,
      { row = util.offset_to_pos(text, properties.close_s), del = 0, lines = property_lines(setup, unit .. unit) }
    )
  else
    vim.list_extend(at_end, { unit .. '<properties>' })
    vim.list_extend(at_end, property_lines(setup, unit .. unit))
    table.insert(at_end, unit .. '</properties>')
  end

  if plugins and plugins.close_s then
    local indent = indent_at(text, plugins.open_s) .. unit
    table.insert(
      edits,
      { row = util.offset_to_pos(text, plugins.close_s), del = 0, lines = indented(plugin_block(setup, unit), indent) }
    )
  else
    vim.list_extend(at_end, { unit .. '<build>', unit .. unit .. '<plugins>' })
    vim.list_extend(at_end, indented(plugin_block(setup, unit), unit .. unit .. unit))
    vim.list_extend(at_end, { unit .. unit .. '</plugins>', unit .. '</build>' })
  end

  if #at_end > 0 then
    table.insert(edits, { row = util.offset_to_pos(text, info.project.close_s or #text), del = 0, lines = at_end })
  end

  return edits
end

return M
