---@mod java-tools.tools.gradle.script build script model
---
---@brief [[
---What a Gradle build declares beyond plain coordinates: the subprojects, included
---builds and version catalogs of settings.gradle(.kts), the plugins of a script, and
---versions kept in variables. It also writes plugins into a script, for every tool
---that needs one.
---
---Versions kept in variables. A version written
---as `$slf4jVersion`, `${property("junitVersion")}` or `${jacksonVersion}` resolves to
---the line that defines it, in the script itself, the root script or
---gradle.properties, so upgrades change the definition and not the reference.
---@brief ]]

local block = require('java-tools.tools.gradle.script.block')
local plugins = require('java-tools.tools.gradle.script.plugins')
local util = require('java-tools.core.util')
local variables = require('java-tools.tools.gradle.script.variables')

local M = {
  block = block.block,
  plugins = plugins.plugins,
  plugin_edits = plugins.plugin_edits,
  variables = variables.variables,
  variable_of = variables.variable_of,
  set_variable = variables.set_variable,
}

---@class java-tools.gradle.Settings
---@field projects string[] project paths, like `:core` or `:libs:util`
---@field builds string[] folders of included builds, relative to the root
---@field catalogs java-tools.gradle.CatalogDecl[] version catalogs the settings declare

---@class java-tools.gradle.CatalogDecl
---@field name string catalog name, like `libs` or `tools`
---@field file string|nil path as written in `from(files("..."))`, relative to the root; nil
---   for a published artifact or any source that is not a literal path

---Strings inside the parentheses or after the keyword of a settings call.
---@param line string
---@return string[]
local function quoted(line)
  local out = {}

  for s in line:gmatch('["\']([^"\']+)["\']') do
    table.insert(out, s)
  end

  return out
end

---Version catalogs declared in `dependencyResolutionManagement { versionCatalogs { } }`,
---written `create("name") { from(...) }` in Kotlin and `name { from ... }` in Groovy.
---A name declared twice keeps the last source, so `libs` can be pointed at another file.
---@param lines string[]
---@return java-tools.gradle.CatalogDecl[]
local function catalog_decls(lines)
  local out, by_name, current = {}, {}, nil
  local outer_open, outer_close = block.block(lines, 'dependencyResolutionManagement')

  if not outer_close then
    return out
  end

  local open, close = block.block(lines, 'versionCatalogs', outer_open + 2, outer_close + 1)

  for i = (open or 0) + 2, close or 0 do
    local code = lines[i]:gsub('//.*$', '')
    local name = code:match('^%s*create%s*%(%s*["\']([%w_]+)["\']')
      or code:match('^%s*register%s*%(%s*["\']([%w_]+)["\']')
      or code:match('^%s*([%a_][%w_]*)%s*{')

    if name then
      current = by_name[name] or { name = name }

      if not by_name[name] then
        by_name[name] = current
        table.insert(out, current)
      end
    end

    local source = code:match('%f[%w]from%s*%(?%s*(.*)$')

    if current and source then
      current.file = source:match('^files%s*%(%s*["\']([^"\']+)["\']')
    end
  end

  return out
end

---Reads settings.gradle or settings.gradle.kts.
---@param root string
---@return java-tools.gradle.Settings
function M.settings(root)
  local out = { projects = {}, builds = {}, catalogs = {} }

  for _, name in ipairs { 'settings.gradle.kts', 'settings.gradle' } do
    local text = util.read_file(vim.fs.joinpath(root, name))

    if text then
      for line in text:gmatch('[^\n]+') do
        local code = line:gsub('//.*$', '')

        if code:match('^%s*include%s*%(?') and not code:match('^%s*includeBuild') then
          for _, path in ipairs(quoted(code)) do
            table.insert(out.projects, path:sub(1, 1) == ':' and path or (':' .. path))
          end
        elseif code:match('^%s*includeBuild') then
          for _, path in ipairs(quoted(code)) do
            table.insert(out.builds, path)
          end
        end
      end

      out.catalogs = catalog_decls(util.lines(text))

      break
    end
  end

  return out
end

---The folder of a project path: `:libs:util` is `<root>/libs/util`.
---@param root string
---@param path string
---@return string
function M.dir_of(root, path)
  local rel = path:gsub('^:', ''):gsub(':', '/')
  return rel == '' and root or vim.fs.joinpath(root, rel)
end

---The project path of a file: the subproject whose folder holds it, '' for the root.
---@param root string
---@param file string
---@return string
function M.project_of(root, file)
  local best = ''
  local best_len = 0

  for _, path in ipairs(M.settings(root).projects) do
    local dir = M.dir_of(root, path)

    if vim.startswith(file, dir .. '/') and #dir > best_len then
      best, best_len = path, #dir
    end
  end

  return best
end

return M
