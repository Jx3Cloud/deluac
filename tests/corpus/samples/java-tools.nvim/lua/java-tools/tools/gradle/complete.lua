---@mod java-tools.tools.gradle.complete Gradle build file completion
---
---@brief [[
---Completion in the files of a Gradle build:
---
---  build.gradle(.kts)    dependency coordinates from Maven Central, `libs.` accessors
---                        of the version catalogs, plugin ids and versions of the Gradle
---                        plugin portal inside `plugins {}`
---  version catalogs      `module = "group:artifact"`, versions, `version.ref` names,
---                        plugin ids, and the libraries a bundle lists
---  settings.gradle(.kts) the project folders `include` takes
---
---Nothing waits on the network. Lookups answer from the cache and a finished fetch
---asks the client to complete again.
---@brief ]]

local catalog = require('java-tools.tools.gradle.catalog')
local complete = require('java-tools.tools.maven.complete')
local portal = require('java-tools.tools.gradle.portal')
local scripts = require('java-tools.tools.gradle.script')
local toml = require('java-tools.tools.gradle.toml')
local util = require('java-tools.core.util')

local central = require('java-tools.tools.maven.central')

local M = {}

local KIND = vim.lsp.protocol.CompletionItemKind

---Plugin ids of the portal that match what was typed.
---@param ctx java-tools.server.Ctx
---@param typed string
---@return lsp.CompletionItem[]
local function plugin_ids(ctx, typed)
  local ids = #typed >= 2 and portal.peek_search(typed, complete.retrigger) or {}

  return complete.items(
    ctx,
    ctx.col - #typed,
    vim.tbl_map(function(id)
      return { label = id }
    end, ids),
    KIND.Module
  )
end

---Completion of a plugin id or version typed in a `plugins {}` entry.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
local function plugin_completion(ctx)
  local typed = ctx.before:match('id%s*%(?%s*["\']([%w%.%-_]*)$')

  if typed then
    return plugin_ids(ctx, typed)
  end

  local id, version = ctx.before:match('id%s*%(?%s*["\']([^"\']+)["\']%s*%)?%s*version%s*%(?%s*["\']([%w%.%-_]*)$')

  if id then
    return complete.versions(ctx, id, portal.marker(id), ctx.col - #version, central.PORTAL)
  end
end

---Completion of the dependency string being typed, like `implementation("org.`.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
local function dependency_completion(ctx)
  local quote_col, coord = ctx.before:match('()[\'"]([%w._:%-]*)$')

  if not quote_col then
    return nil
  end

  local head = ctx.before:sub(1, quote_col - 1)

  if head:match('%a+%s*%(?%s*$') then
    return complete.coordinates(ctx, coord)
  end
end

---Completion in build.gradle and build.gradle.kts.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.script(ctx)
  return catalog.completion(ctx) or plugin_completion(ctx) or dependency_completion(ctx)
end

---Folders of a build that look like projects, as paths with `:` between the levels.
---@param root string
---@param marker fun(dir: string): boolean
---@return string[]
local function project_folders(root, marker)
  local out = {}

  for name, kind in
    vim.fs.dir(root, {
      depth = 3,
      skip = function(dir)
        local base = vim.fs.basename(dir)
        return not (base:match('^%.') or base == 'build' or base == 'src' or base == 'node_modules')
      end,
    })
  do
    if kind == 'directory' and marker(vim.fs.joinpath(root, name)) and name ~= 'buildSrc' then
      table.insert(out, (name:gsub('/', ':')))
    end
  end

  table.sort(out)

  return out
end

---@param dir string
---@return boolean
local function has_build_script(dir)
  return util.exists(vim.fs.joinpath(dir, 'build.gradle')) or util.exists(vim.fs.joinpath(dir, 'build.gradle.kts'))
end

---@param dir string
---@return boolean
local function has_settings(dir)
  return util.exists(vim.fs.joinpath(dir, 'settings.gradle'))
    or util.exists(vim.fs.joinpath(dir, 'settings.gradle.kts'))
end

---Completion of the folders `include` and `includeBuild` take in settings.gradle(.kts).
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.settings(ctx)
  local call = ctx.before:match('^%s*(include%a*)%s*%(?')
  local typed = call and ctx.before:match('["\']([%w:_%-/.]*)$')

  if not typed then
    return nil
  end

  local colon = typed:sub(1, 1) == ':' and ':' or ''
  local labels = {}

  if call == 'includeBuild' then
    for _, dir in ipairs(project_folders(ctx.root, has_settings)) do
      table.insert(labels, { label = (dir:gsub(':', '/')) })
    end
  elseif call == 'include' then
    local declared = {}

    for _, path in ipairs(scripts.settings(ctx.root).projects) do
      declared[path] = true
    end

    for _, dir in ipairs(project_folders(ctx.root, has_build_script)) do
      if not declared[':' .. dir] then
        table.insert(labels, { label = colon .. dir })
      end
    end
  end

  return complete.items(ctx, ctx.col - #typed, labels, KIND.Folder)
end

---The section header a catalog row sits under.
---@param ctx java-tools.server.Ctx
---@return string|nil
local function section_of(ctx)
  for i = ctx.row + 1, 1, -1 do
    local header = ctx.lines[i]:match('^%s*%[([%w%-_]+)%]%s*$')

    if header then
      return header
    end
  end
end

---Completion of the versions of whatever a catalog version belongs to.
---@param ctx java-tools.server.Ctx
---@param cat java-tools.Catalog
---@param section string
---@param key string|nil alias at the start of the row
---@param typed string
---@return lsp.CompletionItem[]|nil
local function catalog_versions(ctx, cat, section, key, typed)
  local start = ctx.col - #typed
  local line_id = ctx.line:match('[^%.%w]id%s*=%s*"([^"]+)"')
  local module = ctx.line:match('module%s*=%s*"([^:"]+:[^:"]+)"')

  if section == 'plugins' and line_id and ctx.before:match('version%s*=%s*"[^"]*$') then
    return complete.versions(ctx, line_id, portal.marker(line_id), start, central.PORTAL)
  elseif section == 'libraries' and module and ctx.before:match('version%s*=%s*"[^"]*$') then
    local g, a = module:match('^([^:]+):(.+)$')
    return complete.versions(ctx, g, a, start)
  elseif section == 'versions' and key then
    for _, l in ipairs(cat.libraries) do
      if l.ref == key then
        return complete.versions(ctx, l.g, l.a, start)
      end
    end

    for _, p in ipairs(cat.plugins) do
      if p.ref == key then
        return complete.versions(ctx, p.id, portal.marker(p.id), start, central.PORTAL)
      end
    end
  end
end

---Completion in a version catalog.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.catalog(ctx)
  local section = section_of(ctx)
  local typed = ctx.before:match('"([^"]*)$')

  if not (section and typed) then
    return nil
  end

  local cat = toml.catalog(ctx.lines)
  local key = ctx.before:match('^%s*([%w%-_.]+)%s*=')

  if section == 'bundles' then
    local libs = {}

    for _, l in ipairs(cat.libraries) do
      table.insert(libs, { label = l.key, detail = l.g .. ':' .. l.a })
    end

    return complete.items(ctx, ctx.col - #typed, libs, KIND.Reference)
  end

  if ctx.before:match('version%.ref%s*=%s*"[^"]*$') then
    local refs = {}

    for name, v in pairs(cat.versions) do
      table.insert(refs, { label = name, detail = v.value })
    end

    table.sort(refs, function(a, b)
      return a.label < b.label
    end)

    return complete.items(ctx, ctx.col - #typed, refs, KIND.Reference)
  end

  local module = ctx.before:match('module%s*=%s*"[^"]*$') ~= nil

  if module or (section == 'libraries' and ctx.before:match('^%s*[%w%-_.]+%s*=%s*"[^"]*$')) then
    return complete.coordinates(ctx, typed, { module = module })
  end

  if section == 'plugins' and ctx.before:match('[^%.%w]id%s*=%s*"[^"]*$') then
    return plugin_ids(ctx, typed)
  end

  return catalog_versions(ctx, cat, section, key, typed)
end

return M
