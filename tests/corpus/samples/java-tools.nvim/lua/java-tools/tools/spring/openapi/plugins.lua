---@mod java-tools.tools.spring.openapi.plugins springdoc at build time
---
---@brief [[
---springdoc can write the spec during the build, so CI and the editor get the same
---file without a running app:
---
---  Maven   springdoc-openapi-maven-plugin, with spring-boot-maven-plugin starting the
---          app around the integration-test phase. `mvn verify` writes target/openapi.json
---  Gradle  the org.springdoc.openapi-gradle-plugin. `gradle generateOpenApiDocs` writes
---          build/openapi.json
---
---Adding the plugin edits the build file through the maven tool, so the edit is
---undoable and jdtls reimports the project. Running it uses the maven and gradle
---tools' build terminal.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

local MAVEN_PLUGIN = 'springdoc-openapi-maven-plugin'
local GRADLE_PLUGIN = 'org.springdoc.openapi-gradle-plugin'
local GRADLE_PLUGIN_METADATA = 'https://plugins.gradle.org/m2/org/springdoc/openapi-gradle-plugin/'
  .. 'org.springdoc.openapi-gradle-plugin.gradle.plugin/'
  .. 'maven-metadata.xml'

---@param root string
---@return boolean
function M.configured(root)
  local p = require('java-tools.core.project').get(root)
  return p.text:find(MAVEN_PLUGIN, 1, true) ~= nil or p.text:find(GRADLE_PLUGIN, 1, true) ~= nil
end

---Indentation of the line that holds byte `offset`.
---@param text string
---@param offset integer
---@return string
local function indent_at(text, offset)
  local row = util.offset_to_pos(text, offset)
  return (vim.split(text, '\n', { plain = true })[row + 1] or ''):match('^%s*')
end

---Prefixes every line with `indent`.
---@param lines string[]
---@param indent string
---@return string[]
local function indented(lines, indent)
  return vim.tbl_map(function(l)
    return l == '' and l or (indent .. l)
  end, lines)
end

---The XML of the springdoc plugin and the start and stop of the app around it.
---@param version string
---@param docs_url string
---@param unit string one level of indentation
---@return string[] springdoc, string[] boot_executions the <execution> elements, without their <executions>
local function maven_blocks(version, docs_url, unit)
  local u, uu, uuu = unit, unit:rep(2), unit:rep(3)

  local springdoc = {
    '<plugin>',
    u .. '<groupId>org.springdoc</groupId>',
    u .. '<artifactId>' .. MAVEN_PLUGIN .. '</artifactId>',
    u .. '<version>' .. version .. '</version>',
    u .. '<executions>',
    uu .. '<execution>',
    uuu .. '<id>integration-test</id>',
    uuu .. '<goals>',
    uuu .. unit .. '<goal>generate</goal>',
    uuu .. '</goals>',
    uu .. '</execution>',
    u .. '</executions>',
    u .. '<configuration>',
    uu .. '<apiDocsUrl>' .. docs_url .. '</apiDocsUrl>',
    uu .. '<outputFileName>openapi.json</outputFileName>',
    u .. '</configuration>',
    '</plugin>',
  }

  local executions = {
    '<execution>',
    u .. '<id>pre-integration-test</id>',
    u .. '<goals>',
    uu .. '<goal>start</goal>',
    u .. '</goals>',
    '</execution>',
    '<execution>',
    u .. '<id>post-integration-test</id>',
    u .. '<goals>',
    uu .. '<goal>stop</goal>',
    u .. '</goals>',
    '</execution>',
  }

  return springdoc, executions
end

---The edit that makes spring-boot-maven-plugin start the app before the integration
---tests and stop it after, inside its <executions> when it has one.
---@param text string
---@param boot java-tools.pom.Node the spring-boot-maven-plugin element
---@param executions string[]
---@param unit string
---@return java-tools.pom.Edit
function M.boot_executions_edit(text, boot, executions, unit)
  local pom = require('java-tools.tools.maven.pom')
  local existing = pom.child(boot, 'executions')
  local inner = indent_at(text, boot.open_s) .. unit

  if existing and existing.close_s then
    local row = util.offset_to_pos(text, existing.close_s)
    return { row = row, del = 0, lines = indented(executions, inner .. unit) }
  end

  local block = { '<executions>' }
  vim.list_extend(block, indented(executions, unit))
  table.insert(block, '</executions>')

  return { row = util.offset_to_pos(text, boot.close_s), del = 0, lines = indented(block, inner) }
end

---Line edits that add the springdoc plugin to a pom.xml.
---@param text string
---@param version string
---@param docs_url string
---@return java-tools.pom.Edit[]|nil edits, string|nil why
function M.maven_edits(text, version, docs_url)
  local pom = require('java-tools.tools.maven.pom')
  local info = pom.read(text)

  if not info.project then
    return nil, 'no <project> in the pom'
  end

  local unit = pom.indent_unit(text)
  local springdoc, executions = maven_blocks(version, docs_url, unit)
  local build = pom.child(info.project, 'build')
  local plugins = build and pom.child(build, 'plugins')
  local edits = {}

  if not plugins or not plugins.close_s then
    -- No <build><plugins>: write the whole block before </project>.
    local base = unit
    local block = { base .. '<build>', base .. unit .. '<plugins>' }
    vim.list_extend(block, indented(springdoc, base .. unit .. unit))
    vim.list_extend(block, { base .. unit .. '</plugins>', base .. '</build>' })
    local row = util.offset_to_pos(text, info.project.close_s or #text)

    return { { row = row, del = 0, lines = block } }
  end

  local plugin_indent = indent_at(text, plugins.open_s) .. unit
  local boot

  for _, plugin in ipairs(plugins.children) do
    if plugin.name == 'plugin' and pom.child_text(plugin, 'artifactId') == 'spring-boot-maven-plugin' then
      boot = plugin
    end
  end

  if boot and boot.close_s then
    edits[#edits + 1] = M.boot_executions_edit(text, boot, executions, unit)
  end

  local close_row = util.offset_to_pos(text, plugins.close_s)
  edits[#edits + 1] = { row = close_row, del = 0, lines = indented(springdoc, plugin_indent) }

  return edits
end

---The edits that add the springdoc plugin to a Gradle build script.
---@param lines string[]
---@param version string
---@param kotlin boolean
---@return java-tools.pom.Edit[]|nil edits, string|nil why
function M.gradle_edits(lines, version, kotlin)
  return require('java-tools.tools.gradle.script').plugin_edits(lines, GRADLE_PLUGIN, version, { kotlin = kotlin })
end

---Latest version of the springdoc build plugin, from Maven Central or the Gradle portal.
---@param build 'maven'|'gradle'
---@param cb fun(version: string|nil)
local function latest(build, cb)
  if build == 'maven' then
    return require('java-tools.tools.maven.central').latest('org.springdoc', MAVEN_PLUGIN, cb)
  end

  util.http(GRADLE_PLUGIN_METADATA, function(body)
    cb(body and body:match('<release>([^<]+)</release>'))
  end)
end

---Adds the springdoc plugin to the project's build file.
---@param root string
---@param docs_url string where the started app serves its spec
---@param cb? fun(ok: boolean)
function M.add(root, docs_url, cb)
  cb = cb or function() end
  local p = require('java-tools.core.project').get(root)
  local edit = require('java-tools.tools.maven.edit')

  latest(p.build, function(version)
    if not version then
      util.error('Could not look up the springdoc plugin version')
      return cb(false)
    end

    if p.build == 'maven' then
      local file = vim.fs.joinpath(root, 'pom.xml')
      local edits, why = M.maven_edits(edit.text(file), version, docs_url)

      if not edits then
        util.error(why --[[@as string]])
        return cb(false)
      end

      edit.apply(file, edits)
    elseif p.build == 'gradle' then
      local script = vim.fs.joinpath(root, p.kotlin_dsl and 'build.gradle.kts' or 'build.gradle')
      local edits, why = M.gradle_edits(edit.lines(script), version, p.kotlin_dsl)

      if not edits then
        util.error(why --[[@as string]])
        return cb(false)
      end

      edit.apply(script, edits)
    else
      util.error('Not a Maven or Gradle project')
      return cb(false)
    end

    util.notify('Added the springdoc plugin ' .. version .. ' to the build')
    cb(true)
  end)
end

---Runs the build step that writes the spec, in the build terminal.
---@param root string
function M.run(root)
  local p = require('java-tools.core.project').get(root)

  if p.build == 'maven' then
    require('java-tools.tools.maven.actions').run_goals(p, 'verify -DskipTests')
  elseif p.build == 'gradle' then
    require('java-tools.tools.gradle.actions').run_tasks(p, 'generateOpenApiDocs')
  else
    util.error('Not a Maven or Gradle project')
  end
end

return M
