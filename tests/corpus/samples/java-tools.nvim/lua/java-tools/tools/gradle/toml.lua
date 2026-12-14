---@mod java-tools.tools.gradle.toml version catalog files
---
---@brief [[
---Reads and edits Gradle version catalog files, line by line so comments and layout
---stay, and finds which catalogs a build declares: the default
---gradle/libs.versions.toml and the ones settings.gradle(.kts) adds or redefines.
---Edits use the |java-tools.pom.Edit| shape.
---@brief ]]

local script = require('java-tools.tools.gradle.script')
local util = require('java-tools.core.util')

local M = {}

---Every version catalog the build declares. The default `gradle/libs.versions.toml` counts
---unless the settings define `libs` themselves. Catalogs whose file is unknown or missing
---have no path.
---@param root string
---@return java-tools.catalog.Ref[]
function M.declared(root)
  local out, has_libs = {}, false

  for _, decl in ipairs(script.settings(root).catalogs) do
    local path = decl.file and (decl.file:sub(1, 1) == '/' and decl.file or vim.fs.joinpath(root, decl.file))

    table.insert(out, { name = decl.name, path = path and util.exists(path) and path or nil })
    has_libs = has_libs or decl.name == 'libs'
  end

  local default = vim.fs.joinpath(root, 'gradle', 'libs.versions.toml')

  if not has_libs and util.exists(default) then
    table.insert(out, 1, { name = 'libs', path = default })
  end

  return out
end

---The declared catalogs that have a file to read.
---@param root string
---@return java-tools.catalog.Ref[]
function M.files(root)
  return vim.tbl_filter(function(ref)
    return ref.path ~= nil
  end, M.declared(root))
end

---Whether a file is a version catalog: named like one, or declared by the settings.
---@param root string
---@param path string
---@return boolean
function M.is_catalog(root, path)
  if vim.fs.basename(path):match('%.versions%.toml$') then
    return true
  end

  for _, ref in ipairs(M.files(root)) do
    if vim.fs.normalize(ref.path) == vim.fs.normalize(path) then
      return true
    end
  end

  return false
end

---@class java-tools.catalog.Library
---@field key string alias in [libraries], like `spring-boot-starter-web`
---@field g string
---@field a string
---@field v string|nil literal version
---@field ref string|nil version.ref
---@field row integer

---@class java-tools.catalog.Ref
---@field name string catalog name, the first word of its accessors
---@field path string|nil file of the catalog, nil when it cannot be read locally, as for
---   a catalog imported from a published artifact

---@class java-tools.Catalog
---@field versions table<string, { value: string, row: integer }>
---@field libraries java-tools.catalog.Library[]
---@field plugins { key: string, id: string, v: string|nil, ref: string|nil, row: integer }[]
---@field sections table<string, { start: integer, last: integer }> 0-based header row and last non-blank row

---Reads the text of a version catalog.
---@param lines string[]
---@return java-tools.Catalog
function M.catalog(lines)
  local cat = { versions = {}, libraries = {}, plugins = {}, sections = {} }
  local section

  for i, raw in ipairs(lines) do
    local line = raw:gsub('%s*#.*$', '')
    local header = line:match('^%s*%[([%w%-_]+)%]%s*$')

    if header then
      section = header
      cat.sections[section] = { start = i - 1, last = i - 1 }
    elseif section and line:match('%S') then
      cat.sections[section].last = i - 1
      local key, value = line:match('^%s*([%w%-_.]+)%s*=%s*(.-)%s*$')

      if key then
        if section == 'versions' then
          local v = value:match('^"([^"]*)"$')
            or value:match('strictly%s*=%s*"([^"]+)"')
            or value:match('require%s*=%s*"([^"]+)"')

          if v then
            cat.versions[key] = { value = v, row = i - 1 }
          end
        elseif section == 'libraries' then
          local lib = { key = key, row = i - 1 }
          local str = value:match('^"([^"]+)"$')

          if str then
            local p = vim.split(str, ':', { plain = true })
            lib.g, lib.a, lib.v = p[1], p[2], p[3]
          else
            local module = value:match('module%s*=%s*"([^"]+)"')

            if module then
              lib.g, lib.a = module:match('^([^:]+):(.+)$')
            else
              lib.g = value:match('group%s*=%s*"([^"]+)"')
              lib.a = value:match('name%s*=%s*"([^"]+)"')
            end

            lib.ref = value:match('version%.ref%s*=%s*"([^"]+)"')
            lib.v = value:match('version%s*=%s*"([^"]+)"')
          end

          if lib.g and lib.a then
            table.insert(cat.libraries, lib)
          end
        elseif section == 'plugins' then
          local id = value:match('id%s*=%s*"([^"]+)"')

          if id then
            table.insert(cat.plugins, {
              key = key,
              id = id,
              v = value:match('version%s*=%s*"([^"]+)"'),
              ref = value:match('version%.ref%s*=%s*"([^"]+)"'),
              row = i - 1,
            })
          end
        end
      end
    end
  end

  return cat
end

---Catalog alias for an artifact: `spring-boot-starter-web`, made unique.
---@param cat java-tools.Catalog
---@param a string
---@return string
function M.alias_for(cat, a)
  local base = a:gsub('[^%w%-]', '-'):lower()
  local key = base
  local n = 2

  local function taken(k)
    for _, l in ipairs(cat.libraries) do
      if l.key == k then
        return true
      end
    end

    return false
  end

  while taken(key) do
    key = base .. '-' .. n
    n = n + 1
  end

  return key
end

---The accessor Gradle generates for an alias: `libs.spring.boot.starter.web`, or
---`libs.bundles.web` for a bundle.
---@param key string alias as written in the catalog
---@param name string catalog name, like `libs`
---@param namespace? 'bundles'|'plugins'|'versions' nil for a library
---@return string
function M.accessor(key, name, namespace)
  return name .. '.' .. (namespace and (namespace .. '.') or '') .. key:gsub('[%-_]', '.')
end

---Edits that add a library (and its version) to the catalog.
---@param lines string[]
---@param g string
---@param a string
---@param v string|nil nil when a platform or BOM manages it
---@return java-tools.pom.Edit[] edits, string key
function M.catalog_add(lines, g, a, v)
  local cat = M.catalog(lines)

  for _, l in ipairs(cat.libraries) do
    if l.g == g and l.a == a then
      return {}, l.key
    end
  end

  local key = M.alias_for(cat, a)
  local edits = {}
  local lib_line

  if v then
    local vkey = key

    if cat.versions[vkey] and cat.versions[vkey].value ~= v then
      vkey = vkey .. '-' .. v:gsub('%W', '')
    end

    if not cat.versions[vkey] then
      local sec = cat.sections.versions

      if sec then
        table.insert(edits, { row = sec.last + 1, del = 0, lines = { ('%s = "%s"'):format(vkey, v) } })
      else
        table.insert(edits, { row = 0, del = 0, lines = { '[versions]', ('%s = "%s"'):format(vkey, v), '' } })
      end
    end

    lib_line = ('%s = { module = "%s:%s", version.ref = "%s" }'):format(key, g, a, vkey)
  else
    lib_line = ('%s = { module = "%s:%s" }'):format(key, g, a)
  end

  local sec = cat.sections.libraries

  if sec then
    table.insert(edits, { row = sec.last + 1, del = 0, lines = { lib_line } })
  else
    table.insert(edits, { row = #lines, del = 0, lines = { '', '[libraries]', lib_line } })
  end

  return edits, key
end

---Edit that sets a catalog version: the [versions] entry for a ref, or the literal.
---@param lines string[]
---@param lib java-tools.catalog.Library
---@param version string
---@return java-tools.pom.Edit|nil
function M.catalog_set_version(lines, lib, version)
  local cat = M.catalog(lines)

  if lib.ref then
    local entry = cat.versions[lib.ref]

    if not entry then
      return nil
    end

    local line = lines[entry.row + 1]
    local s, e = line:find('"' .. entry.value .. '"', 1, true)

    return s and { row = entry.row, del = 1, lines = { line:sub(1, s) .. version .. line:sub(e) } } or nil
  end

  if lib.v then
    local line = lines[lib.row + 1]
    local needle = lib.v
    local s, e = line:find(':' .. needle .. '"', 1, true)

    if s then
      return { row = lib.row, del = 1, lines = { line:sub(1, s) .. version .. line:sub(e) } }
    end

    s, e = line:find('version%s*=%s*"' .. needle:gsub('%p', '%%%0') .. '"')

    if s then
      local seg = line:sub(s, e):gsub('"[^"]*"', '"' .. version .. '"')
      return { row = lib.row, del = 1, lines = { line:sub(1, s - 1) .. seg .. line:sub(e + 1) } }
    end
  end
end

return M
