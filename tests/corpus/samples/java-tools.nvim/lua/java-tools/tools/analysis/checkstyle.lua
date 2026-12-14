---@mod java-tools.tools.analysis.checkstyle how Checkstyle can be silenced in a project
---
---@brief [[
---Checkstyle only honors `@SuppressWarnings("checkstyle:rule")` when its configuration has
---`SuppressWarningsHolder` in `TreeWalker` and `SuppressWarningsFilter` in `Checker`, and
---`// CHECKSTYLE:OFF` comments with a `SuppressionCommentFilter`. This reads the
---configuration the build points at, says which of the two works, and adds the first to
---a configuration that has neither.
---@brief ]]

local edit = require('java-tools.tools.maven.edit')
local pom = require('java-tools.tools.maven.pom')
local project = require('java-tools.core.project')
local util = require('java-tools.core.util')
local xml = require('java-tools.tools.analysis.xml')

local M = {}

-- Configurations that ship inside Checkstyle. Google's already allows annotations, Sun's can't be changed.
local BUILT_IN = { ['google_checks.xml'] = 'annotation', ['sun_checks.xml'] = 'builtin' }

local HOLDER = 'SuppressWarningsHolder'
local FILTER = 'SuppressWarningsFilter'

---@class java-tools.analysis.CheckstyleState
---@field kind 'annotation'|'comment'|'allow'|'builtin'|'missing'
---  `allow`: the configuration can be edited to allow annotations. `builtin`: it ships
---  inside Checkstyle. `missing`: no configuration file was found.
---@field path? string The configuration file.

---@param root string
---@return string|nil named, string|nil path, string|nil text
local function config_file(root)
  local build = project.get(root).text
  local named = build:match('<configLocation>%s*([^<%s]+)%s*</configLocation>')
    or build:match('config[Ff]ile[^\n]-["\']([^"\']+)["\']')
  local candidates = { 'config/checkstyle/checkstyle.xml', 'checkstyle.xml' }

  if named then
    table.insert(candidates, 1, named)
  end

  for _, rel in ipairs(candidates) do
    local path = vim.fs.joinpath(root, rel)
    local text = util.read_file(path)

    if text then
      return named, path, text
    end
  end

  return named
end

---@param root string
---@return java-tools.analysis.CheckstyleState
function M.state(root)
  local named, path, text = config_file(root)
  local built_in = named and BUILT_IN[vim.fs.basename(named)]

  if built_in then
    return { kind = built_in }
  end

  if not text then
    return { kind = 'missing' }
  end

  if text:find(FILTER, 1, true) and text:find(HOLDER, 1, true) then
    return { kind = 'annotation', path = path }
  end

  if text:find('SuppressionCommentFilter', 1, true) then
    return { kind = 'comment', path = path }
  end

  return { kind = 'allow', path = path }
end

---@param node java-tools.analysis.Node
---@param name string
---@return java-tools.analysis.Node|nil
local function module_named(node, name)
  for _, child in ipairs(node.children) do
    if child.name == 'module' and child.attrs.name == name then
      return child
    end
  end
end

---The edits that add what a configuration lacks: the filter under `Checker` and the
---holder under `TreeWalker`, each on a line of its own before the walker's contents end.
---@param text string
---@return java-tools.pom.Edit[]|nil edits, string|nil why
function M.allow_edits(text)
  local root = xml.read(text)
  local checker = xml.first(root, 'module')
  local walker = checker and module_named(checker, 'TreeWalker')

  if not (checker and checker.attrs.name == 'Checker' and walker and walker.close_s) then
    return nil, 'the configuration has no Checker with a TreeWalker'
  end

  local rows = util.lines(text)
  local unit = pom.indent_unit(text)
  local walker_row = util.offset_to_pos(text, walker.open_s)
  local indent = rows[walker_row + 1]:match('^%s*')
  local edits = {}

  if not text:find(FILTER, 1, true) then
    table.insert(edits, { row = walker_row, del = 0, lines = { indent .. '<module name="' .. FILTER .. '"/>' } })
  end

  if not text:find(HOLDER, 1, true) then
    local row = util.offset_to_pos(text, walker.close_s)

    table.insert(edits, { row = row, del = 0, lines = { indent .. unit .. '<module name="' .. HOLDER .. '"/>' } })
  end

  return edits
end

---Adds the filter and the holder to a configuration file.
---@param path string
---@return boolean ok, string|nil why
function M.allow(path)
  local edits, why = M.allow_edits(edit.text(path))

  if not edits then
    return false, why
  end

  local ok = edit.apply(path, edits, { reload = false })

  return ok, not ok and 'the file could not be written' or nil
end

---Why a configuration can't be used to silence findings, for the states that have no fix.
---@param state java-tools.analysis.CheckstyleState
---@return string
function M.explain(state)
  if state.kind == 'builtin' then
    return "The build uses Checkstyle's built-in sun_checks.xml, which can't be edited. "
      .. 'Copy it into the project and point the plugin at the copy to allow suppression.'
  end

  return 'No Checkstyle configuration file was found in the project, so there is none to allow suppression in.'
end

return M
