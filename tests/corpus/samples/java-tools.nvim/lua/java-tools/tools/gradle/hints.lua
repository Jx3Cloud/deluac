---@mod java-tools.tools.gradle.hints version hints in Gradle build files
---
---@brief [[
---Hints on every dependency and plugin version that has a newer release, in
---build.gradle, build.gradle.kts and version catalogs like gradle/libs.versions.toml,
---with a code action that upgrades it.
---
---The hint sits where the version is written. When the version lives somewhere else,
---the upgrade goes to its definition: the line of the `val`, `ext` entry or property
---a script refers to, or the catalog entry. A catalog accessor in a script, like
---`implementation(libs.guava)`, is hinted with the version of its catalog entry and
---upgraded there.
---
---Lookups never wait on the network: Maven Central and the plugin portal answer from
---the cache and the buffer is diagnosed again when a background fetch finishes.
---@brief ]]

local build = require('java-tools.tools.gradle.build')
local catalog = require('java-tools.tools.gradle.catalog')
local complete = require('java-tools.tools.maven.complete')
local portal = require('java-tools.tools.gradle.portal')
local scripts = require('java-tools.tools.gradle.script')
local toml = require('java-tools.tools.gradle.toml')
local util = require('java-tools.core.util')

local central = require('java-tools.tools.maven.central')

local M = {}

---An LSP range on one row of a file.
---@param line string
---@param row integer 0-based
---@param s integer 0-based start column
---@param e integer column after the text
---@return lsp.Range
local function range_of(line, row, s, e)
  return { start = util.to_lsp(line, row, s), ['end'] = util.to_lsp(line, row, e) }
end

---Where the version of a dependency is written in its line: columns of the text.
---@param line string
---@param dep { g: string, a: string, v: string }
---@return integer|nil s, integer|nil e 0-based start and the column after
local function version_cols(line, dep)
  local coordinate = dep.g .. ':' .. dep.a .. ':' .. dep.v
  local s = line:find(coordinate, 1, true)

  if s then
    s = s + #dep.g + #dep.a + 1
    return s, s + #dep.v
  end

  local _, e = line:find('version%s*[:=]%s*["\']' .. util.pesc(dep.v))

  if e then
    return e - #dep.v, e
  end
end

---The place a variable's value is defined, as an upgrade target.
---@param var java-tools.gradle.Variable
---@return { uri: string, range: lsp.Range }|nil
local function variable_target(var)
  local line = util.lines(util.file_text(var.file) or '')[var.row + 1]
  local s, e

  if line then
    s, e = line:find(var.value, 1, true)
  end

  if s and e then
    return { uri = vim.uri_from_fname(var.file), range = range_of(line, var.row, s - 1, e) }
  end
end

---The site of a library or plugin of a catalog: the version where the catalog writes it.
---@param cat java-tools.Catalog
---@param lines string[] the catalog file
---@param item java-tools.catalog.Library|table library or plugin, as read from the catalog
---@return java-tools.HintSite|nil
local function item_site(cat, lines, item)
  local entry = item.ref and cat.versions[item.ref]
  local value = item.v or (entry and entry.value)
  local row = item.v and item.row or (entry and entry.row)
  local line = row and lines[row + 1]

  if not (value and line) then
    return nil
  end

  local g, a = item.g, item.a
  local extra = {}

  if item.id then
    g, a, extra = item.id, portal.marker(item.id), { label = item.id, repo = central.PORTAL }
  end

  local s, e

  if item.v then
    s, e = version_cols(line, { g = g, a = a, v = value })
  else
    local open, close = line:find('"' .. util.pesc(value) .. '"')

    if open then
      s, e = open, close - 1
    end
  end

  if s then
    return vim.tbl_extend('force', { g = g, a = a, current = value, range = range_of(line, row, s, e) }, extra)
  end
end

---The hint site of a catalog accessor written in a script: it shows on the accessor and
---upgrades the version in the catalog file.
---@param ctx java-tools.server.Ctx
---@param set java-tools.catalog.Set|nil
---@param accessor string
---@param row integer 0-based row of the script
---@param kind 'library'|'plugin'
---@return java-tools.HintSite|nil
local function accessor_site(ctx, set, accessor, row, kind)
  local entry = set and catalog.resolve(set, accessor)
  local site = entry and entry.kind == kind and item_site(entry.model.cat, entry.model.lines, entry.item)
  local line = ctx.lines[row + 1]
  local s = site and line:find(accessor, 1, true)

  if not s then
    return nil
  end

  site.target = { uri = vim.uri_from_fname(entry.model.path), range = site.range }
  site.range = range_of(line, row, s - 1, s - 1 + #accessor)

  return site
end

---Hint sites of a build script: inline versions, variables, plugins and catalog accessors.
---@param ctx java-tools.server.Ctx
---@return java-tools.HintSite[]
local function script_sites(ctx)
  local sites = {}
  local vars = scripts.variables(ctx.path, ctx.root)
  local set = catalog.read(ctx.root)

  for _, d in ipairs(build.deps(ctx.lines)) do
    local line = ctx.lines[d.row + 1]
    local alias_site = d.alias and accessor_site(ctx, set, d.alias, d.row, 'library')

    if alias_site then
      table.insert(sites, alias_site)
    end

    if d.g and d.v then
      local s, e = version_cols(line, d)
      local var = scripts.variable_of(d.v, vars)
      local site = { g = d.g, a = d.a, current = d.v }

      if s and not d.v:find('$', 1, true) then
        site.range = range_of(line, d.row, s, e)
        table.insert(sites, site)
      elseif s and var then
        site.current = var.value
        site.range = range_of(line, d.row, s, e)
        site.target = variable_target(var)
        table.insert(sites, site)
      end
    end
  end

  for _, plugin in ipairs(scripts.plugins(ctx.lines)) do
    local alias_site = plugin.alias and accessor_site(ctx, set, plugin.alias, plugin.row, 'plugin')

    if alias_site then
      table.insert(sites, alias_site)
    end

    local var = plugin.version and scripts.variable_of(plugin.version, vars)
    local current = var and var.value or plugin.version

    if plugin.id and current and plugin.s and (var or not current:find('$', 1, true)) then
      table.insert(sites, {
        g = plugin.id,
        a = portal.marker(plugin.id),
        current = current,
        range = range_of(ctx.lines[plugin.row + 1], plugin.row, plugin.s, plugin.e),
        target = var and variable_target(var) or nil,
        label = plugin.id,
        repo = central.PORTAL,
      })
    end
  end

  return sites
end

---Hint sites of a version catalog: literal versions of libraries and plugins, and
---the `[versions]` entries they refer to.
---@param ctx java-tools.server.Ctx
---@return java-tools.HintSite[]
local function catalog_sites(ctx)
  local cat = toml.catalog(ctx.lines)
  local sites = {}
  local referenced = {} ---@type table<string, boolean>

  local function add(item)
    if item.ref and referenced[item.ref] then
      return
    end

    local site = item_site(cat, ctx.lines, item)

    if site then
      if item.ref then
        referenced[item.ref] = true
      end

      table.insert(sites, site)
    end
  end

  for _, l in ipairs(cat.libraries) do
    add(l)
  end

  for _, plugin in ipairs(cat.plugins) do
    add(plugin)
  end

  return sites
end

---@param ctx java-tools.server.Ctx
---@return java-tools.HintSite[]
function M.sites(ctx)
  return toml.is_catalog(ctx.root, ctx.path) and catalog_sites(ctx) or script_sites(ctx)
end

---Hints on outdated versions of the buffer.
---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]
function M.diagnostics(ctx)
  local again = complete.rediagnose(ctx.buf)
  local out = {}

  for _, site in ipairs(M.sites(ctx)) do
    local hint = complete.hint(site, again)

    if hint then
      table.insert(out, hint)
    end
  end

  return out
end

---Code actions that upgrade the outdated versions the range touches.
---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]
function M.actions(ctx, range)
  return complete.hint_actions(ctx, range, M.diagnostics(ctx))
end

return M
