---@mod java-tools.tools.analysis.detect what the build configures
---
---@brief [[
---Reads the build files for the analysis tools the project already uses, so they run
---with the project's own configuration and version:
---
---  Error Prone  `-Xplugin:ErrorProne` or `error_prone_core` in the Maven compiler
---               plugin, or the `net.ltgt.errorprone` Gradle plugin
---  SpotBugs     `spotbugs-maven-plugin`, or the `com.github.spotbugs` Gradle plugin
---  PMD          `maven-pmd-plugin`, or Gradle's `pmd` plugin
---  Checkstyle   `maven-checkstyle-plugin`, or Gradle's `checkstyle` plugin
---@brief ]]

local pom = require('java-tools.tools.maven.pom')
local script = require('java-tools.tools.gradle.script')
local util = require('java-tools.core.util')

local M = {}

---Maven plugin artifacts that mean a tool, and Gradle plugin ids.
local MAVEN = {
  spotbugs = 'spotbugs-maven-plugin',
  pmd = 'maven-pmd-plugin',
  checkstyle = 'maven-checkstyle-plugin',
}

local GRADLE = {
  errorprone = 'net.ltgt.errorprone',
  spotbugs = 'com.github.spotbugs',
  pmd = 'pmd',
  checkstyle = 'checkstyle',
}

---Every `<plugin>` of a pom: its build, its plugin management, its reporting and its profiles.
---@param info java-tools.pom.Info
---@return java-tools.pom.Node[]
local function plugin_nodes(info)
  local nodes = vim.tbl_map(function(p)
    return p.node
  end, info.plugins)

  if not info.project then
    return nodes
  end

  local lists = { pom.find(info.project, 'reporting/plugins') }

  for _, profile in ipairs((pom.child(info.project, 'profiles') or { children = {} }).children) do
    table.insert(lists, pom.find(profile, 'build/plugins'))
    table.insert(lists, pom.find(profile, 'reporting/plugins'))
  end

  for _, list in ipairs(lists) do
    for _, plugin in ipairs(list.children) do
      table.insert(nodes, plugin)
    end
  end

  return nodes
end

---Whether any text below a node mentions Error Prone.
---@param node java-tools.pom.Node
---@return boolean
local function mentions_errorprone(node)
  if node.text and (node.text:find('ErrorProne', 1, true) or node.text == 'error_prone_core') then
    return true
  end

  return vim.iter(node.children):any(mentions_errorprone)
end

---@param text string
---@return table<string, boolean>
local function maven_tools(text)
  local found = {}

  for _, node in ipairs(plugin_nodes(pom.read(text))) do
    local artifact = pom.child_text(node, 'artifactId')

    for tool, name in pairs(MAVEN) do
      if artifact == name then
        found[tool] = true
      end
    end

    if artifact == 'maven-compiler-plugin' and mentions_errorprone(node) then
      found.errorprone = true
    end
  end

  return found
end

---Plugin ids and catalog aliases a build script applies, from `plugins {}` and `apply plugin`.
---@param lines string[]
---@return string[]
local function gradle_plugin_names(lines)
  local names = {}

  for _, p in ipairs(script.plugins(lines)) do
    table.insert(names, p.id or p.alias)
  end

  -- Kotlin scripts apply the plugins Gradle ships by their accessor, a bare `pmd`.
  local open, close = script.block(lines, 'plugins')

  for i = (open or -1) + 2, (close or -1) + 1 do
    local accessor = lines[i]:match('^%s*([%a_][%w_]*)%s*$')

    if accessor then
      table.insert(names, accessor)
    end
  end

  for line in table.concat(lines, '\n'):gmatch('apply%s*%(?%s*plugin%s*[:=]%s*["\']([^"\']+)["\']') do
    table.insert(names, line)
  end

  return names
end

---@param lines string[]
---@return table<string, boolean>
local function gradle_tools(lines)
  local found = {}

  for _, name in ipairs(gradle_plugin_names(lines)) do
    for tool, id in pairs(GRADLE) do
      -- An alias like `libs.plugins.spotbugs` names the tool, an id is the plugin itself.
      if name == id or vim.startswith(name, id .. '.') or name:lower():find(tool, 1, true) then
        found[tool] = true
      end
    end
  end

  return found
end

---The analysis tools the build files of a project configure.
---@param p java-tools.Project
---@return table<string, boolean> by tool name
function M.tools(p)
  local found = {}

  for _, file in ipairs(p.build_files) do
    local base = vim.fs.basename(file)
    local text = util.file_text(file)
    local tools = {}

    if text and base == 'pom.xml' then
      tools = maven_tools(text)
    elseif text and base:match('^build%.gradle') then
      tools = gradle_tools(util.lines(text))
    end

    found = vim.tbl_extend('force', found, tools)
  end

  return found
end

---Folders of the modules of a build, the root first.
---@param p java-tools.Project
---@return string[]
function M.modules(p)
  local dirs = {}

  for _, file in ipairs(p.build_files) do
    local base = vim.fs.basename(file)
    local dir = vim.fs.dirname(file)

    if (base == 'pom.xml' or base:match('^build%.gradle')) and not vim.list_contains(dirs, dir) then
      table.insert(dirs, dir)
    end
  end

  return dirs
end

---The module folder that holds a file: the nearest folder below the root with a build file.
---@param p java-tools.Project
---@param path string
---@return string
function M.module_of(p, path)
  local best = p.root

  for _, dir in ipairs(M.modules(p)) do
    if vim.startswith(path, dir .. '/') and #dir > #best then
      best = dir
    end
  end

  return best
end

return M
