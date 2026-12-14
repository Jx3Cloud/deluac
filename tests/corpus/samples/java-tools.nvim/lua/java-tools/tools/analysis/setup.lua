---@mod java-tools.tools.analysis.setup adding SpotBugs or PMD to a build
---
---@brief [[
---For a project whose build has no analysis tool: adds SpotBugs or PMD to the pom or
---build script with a default configuration, at the latest version on Maven Central
---(Maven) or the Gradle plugin portal (SpotBugs on Gradle; Gradle ships PMD itself).
---@brief ]]

local central = require('java-tools.tools.maven.central')
local detect = require('java-tools.tools.analysis.detect')
local edit = require('java-tools.tools.maven.edit')
local pom = require('java-tools.tools.maven.pom')
local project = require('java-tools.core.project')
local script = require('java-tools.tools.gradle.script')
local util = require('java-tools.core.util')

local M = {}

local SPOTBUGS_PORTAL = 'https://plugins.gradle.org/m2/com/github/spotbugs/'
  .. 'com.github.spotbugs.gradle.plugin/maven-metadata.xml'

M.CHOICES = { 'spotbugs', 'pmd' }

local MAVEN = {
  spotbugs = {
    g = 'com.github.spotbugs',
    a = 'spotbugs-maven-plugin',
    config = { '<effort>Default</effort>', '<threshold>Medium</threshold>' },
  },
  pmd = {
    g = 'org.apache.maven.plugins',
    a = 'maven-pmd-plugin',
    config = {
      '<printFailingErrors>true</printFailingErrors>',
      '<rulesets>',
      '  <ruleset>/category/java/bestpractices.xml</ruleset>',
      '  <ruleset>/category/java/errorprone.xml</ruleset>',
      '</rulesets>',
    },
  },
}

---The `<plugin>` element of a tool, as lines.
---@param tool string
---@param version string
---@param unit string one indent level
---@return string[]
local function plugin_block(tool, version, unit)
  local def = MAVEN[tool]
  local out = {
    '<plugin>',
    unit .. '<groupId>' .. def.g .. '</groupId>',
    unit .. '<artifactId>' .. def.a .. '</artifactId>',
    unit .. '<version>' .. version .. '</version>',
    unit .. '<configuration>',
  }

  for _, line in ipairs(def.config) do
    table.insert(out, unit .. unit .. line)
  end

  vim.list_extend(out, { unit .. '</configuration>', '</plugin>' })

  return out
end

---@param lines string[]
---@param indent string
---@return string[]
local function indented(lines, indent)
  return vim.tbl_map(function(l)
    return indent .. l
  end, lines)
end

---The line edit that adds the plugin to a pom, creating `<build><plugins>` when needed.
---@param text string
---@param tool string
---@param version string
---@return java-tools.pom.Edit|nil edit, string|nil why
function M.maven_edit(text, tool, version)
  local info = pom.read(text)

  if not info.project or not info.project.close_s then
    return nil, 'no <project> in the pom'
  end

  local unit = pom.indent_unit(text)
  local rows = util.lines(text)
  local plugins = pom.find(info.project, 'build/plugins')

  if plugins and plugins.close_s then
    local row = util.offset_to_pos(text, plugins.close_s)
    local indent = (rows[row + 1]:match('^%s*')) .. unit

    return { row = row, del = 0, lines = indented(plugin_block(tool, version, unit), indent) }
  end

  local block = { unit .. '<build>', unit .. unit .. '<plugins>' }

  vim.list_extend(block, indented(plugin_block(tool, version, unit), unit .. unit .. unit))
  vim.list_extend(block, { unit .. unit .. '</plugins>', unit .. '</build>' })

  return { row = util.offset_to_pos(text, info.project.close_s), del = 0, lines = block }
end

---The block that makes the Gradle build write what the tool's reader needs.
---@param tool string
---@param kotlin boolean
---@return string[]
local function gradle_config(tool, kotlin)
  if tool == 'spotbugs' then
    if kotlin then
      return {
        'tasks.withType<com.github.spotbugs.snom.SpotBugsTask>().configureEach {',
        '    reports.maybeCreate("xml").required.set(true)',
        '}',
      }
    end

    return {
      'tasks.withType(com.github.spotbugs.snom.SpotBugsTask).configureEach {',
      '    reports {',
      '        xml {',
      '            required = true',
      '        }',
      '    }',
      '}',
    }
  end

  local sets = "'category/java/bestpractices.xml', 'category/java/errorprone.xml'"

  return {
    'pmd {',
    kotlin and ('    ruleSets = listOf(' .. sets:gsub("'", '"') .. ')') or ('    ruleSets = [' .. sets .. ']'),
    '}',
  }
end

---Line edits that add the tool to a Gradle build script.
---@param lines string[]
---@param tool string
---@param version string|nil The plugin version, none for PMD which Gradle ships.
---@param kotlin boolean
---@return java-tools.pom.Edit[]|nil edits, string|nil why
function M.gradle_edits(lines, tool, version, kotlin)
  local edits, why

  if version then
    edits, why = script.plugin_edits(lines, 'com.github.' .. tool, version, { kotlin = kotlin })
  else
    local _, close = script.block(lines, 'plugins')

    edits = close and { { row = close, del = 0, lines = { kotlin and '    pmd' or "    id 'pmd'" } } }
    why = not close and 'no plugins {} block in the build script' or nil
  end

  if not edits then
    return nil, why
  end

  local config = gradle_config(tool, kotlin)

  table.insert(edits, { row = #lines, del = 0, lines = vim.list_extend({ '' }, config) })

  return edits
end

---@param root string
---@return string|nil
local function gradle_script(root)
  for _, file in ipairs(project.get(root).build_files) do
    if vim.fs.dirname(file) == root and vim.fs.basename(file):match('^build%.gradle') then
      return file
    end
  end
end

---Latest version of a Gradle plugin from the plugin portal.
---@param cb fun(version: string|nil)
local function portal_version(cb)
  util.http(SPOTBUGS_PORTAL, function(body)
    cb(body and body:match('<release>([^<]+)</release>'))
  end)
end

---@param root string
---@param tool string
---@param cb fun(ok: boolean)
local function add_gradle(root, tool, cb)
  local file = gradle_script(root)

  if not file then
    util.error('No Gradle build script at the root')
    return cb(false)
  end

  local function apply(version)
    local edits, why = M.gradle_edits(edit.lines(file), tool, version, file:match('%.kts$') ~= nil)

    if not edits then
      util.error(why --[[@as string]])
      return cb(false)
    end

    cb(edit.apply(file, edits))
  end

  if tool ~= 'spotbugs' then
    return apply(nil)
  end

  portal_version(function(version)
    if not version then
      util.error('Could not look up the SpotBugs plugin version')
      return cb(false)
    end

    apply(version)
  end)
end

---@param root string
---@param tool string
---@param cb fun(ok: boolean)
local function add_maven(root, tool, cb)
  local file = vim.fs.joinpath(root, 'pom.xml')

  central.latest(MAVEN[tool].g, MAVEN[tool].a, function(version)
    if not version then
      util.error('Could not look up the latest version on Maven Central')
      return cb(false)
    end

    local e, why = M.maven_edit(edit.text(file), tool, version)

    if not e then
      util.error(why --[[@as string]])
      return cb(false)
    end

    cb(edit.apply(file, { e }))
  end)
end

---Adds a tool to the project's build.
---@param root string
---@param tool string `spotbugs` or `pmd`
---@param cb? fun(ok: boolean)
function M.add(root, tool, cb)
  cb = cb or function() end
  local p = project.get(root)

  if detect.tools(p)[tool] then
    util.warn(tool .. ' is already configured')
    return cb(false)
  end

  if p.build == 'maven' then
    add_maven(root, tool, cb)
  elseif p.build == 'gradle' then
    add_gradle(root, tool, cb)
  else
    util.error('No Maven or Gradle build here')
    cb(false)
  end
end

---Asks which tool to add, then adds it.
---@param root string
function M.pick(root)
  vim.ui.select(M.CHOICES, { prompt = 'Add to the build' }, function(tool)
    if tool then
      M.add(root, tool, function(ok)
        util.notify(ok and (tool .. ' added to the build') or ('Could not add ' .. tool))
      end)
    end
  end)
end

return M
