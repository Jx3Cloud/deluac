---@mod java-tools.tools.gradle.catalog.model reading version catalogs
---
---@brief [[
---Reads the version catalogs a project declares into entries, one per library, bundle,
---plugin and version, and resolves an accessor like `libs.spring.boot.starter.web` to its entry.
---@brief ]]

local edit = require('java-tools.tools.maven.edit')
local toml = require('java-tools.tools.gradle.toml')

local M = {}

-- Calls Gradle lets you chain after an accessor without changing what it points at.
local CHAINED = { get = true, asProvider = true, orNull = true, getOrElse = true, isPresent = true }

---@class java-tools.catalog.Entry
---@field kind 'library'|'bundle'|'plugin'|'version'
---@field key string alias as written in the toml
---@field accessor string `libs.spring.boot.starter.web`
---@field row integer 0-based line in the toml
---@field detail string coordinates and version, for completion and hover
---@field members? string[] accessors of a bundle's libraries
---@field item? java-tools.catalog.Library|table the library or plugin the toml line declares
---@field model java-tools.catalog.Model the catalog the entry belongs to

---@class java-tools.catalog.Model
---@field name string
---@field path string
---@field lines string[]
---@field cat java-tools.Catalog
---@field entries java-tools.catalog.Entry[]

---@class java-tools.catalog.Set
---@field models table<string, java-tools.catalog.Model> readable catalogs by name
---@field opaque table<string, boolean> declared catalogs that cannot be read locally

---Bundles of a catalog, which may list their libraries over several lines.
---@param lines string[]
---@return { key: string, members: string[], row: integer }[]
function M.bundles(lines)
  local out, section, current = {}, nil, nil

  for i, raw in ipairs(lines) do
    local line = raw:gsub('%s*#.*$', '')
    local header = line:match('^%s*%[([%w%-_]+)%]%s*$')

    if header then
      section, current = header, nil
    elseif section == 'bundles' then
      local key, rest = line:match('^%s*([%w%-_.]+)%s*=%s*(.*)$')

      if key then
        current = { key = key, members = {}, row = i - 1 }
        table.insert(out, current)
      else
        rest = line
      end

      for member in (current and rest or ''):gmatch('"([^"]+)"') do
        table.insert(current.members, member)
      end

      if rest:find(']', 1, true) then
        current = nil
      end
    end
  end

  return out
end

---The version a library or plugin uses, written out.
---@param cat java-tools.Catalog
---@param item { v?: string, ref?: string }
---@return string|nil
local function version_of(cat, item)
  return item.v or (item.ref and cat.versions[item.ref] and cat.versions[item.ref].value) or nil
end

---Reads one catalog file.
---@param ref java-tools.catalog.Ref
---@return java-tools.catalog.Model
local function read_model(ref)
  local lines = edit.lines(ref.path)
  local cat = toml.catalog(lines)
  local model = { name = ref.name, path = ref.path, lines = lines, cat = cat, entries = {} }
  local by_key = {}

  local function add(kind, namespace, key, row, detail, item)
    local entry = {
      kind = kind,
      key = key,
      accessor = toml.accessor(key, ref.name, namespace),
      row = row,
      detail = detail,
      item = item,
      model = model,
    }

    table.insert(model.entries, entry)

    if kind == 'library' then
      by_key[key] = entry
    end

    return entry
  end

  for _, l in ipairs(cat.libraries) do
    local v = version_of(cat, l)
    add('library', nil, l.key, l.row, l.g .. ':' .. l.a .. (v and (':' .. v) or ''), l)
  end

  for _, b in ipairs(M.bundles(lines)) do
    local entry = add('bundle', 'bundles', b.key, b.row, #b.members .. ' libraries')
    entry.members = vim.tbl_map(function(member)
      return by_key[member] and by_key[member].accessor or toml.accessor(member, ref.name)
    end, b.members)
  end

  for _, p in ipairs(cat.plugins) do
    local v = version_of(cat, p)
    add('plugin', 'plugins', p.key, p.row, p.id .. (v and (':' .. v) or ''), p)
  end

  for key, v in pairs(cat.versions) do
    add('version', 'versions', key, v.row, v.value)
  end

  table.sort(model.entries, function(a, b)
    return a.accessor < b.accessor
  end)

  return model
end

---Reads the catalogs a project declares. Nil when it declares none.
---@param root string
---@return java-tools.catalog.Set|nil
function M.read(root)
  local set = { models = {}, opaque = {} }

  for _, ref in ipairs(toml.declared(root)) do
    if ref.path then
      set.models[ref.name] = read_model(ref)
    else
      set.opaque[ref.name] = true
    end
  end

  return (next(set.models) or next(set.opaque)) and set or nil
end

---The entry an accessor points at. Calls chained on it, like `.get`, are ignored.
---An accessor under a catalog that cannot be read counts as the start of an alias, so
---it is never reported as unknown.
---@param set java-tools.catalog.Set
---@param accessor string
---@return java-tools.catalog.Entry|nil entry, boolean partial true when it is the start of an alias
function M.resolve(set, accessor)
  local tokens = vim.split(accessor, '.', { plain = true })
  local name = tokens[1]
  local model = set.models[name]

  if set.opaque[name] then
    return nil, true
  elseif not model then
    return nil, false
  end

  while #tokens > 1 do
    local wanted = table.concat(tokens, '.')

    for _, e in ipairs(model.entries) do
      if e.accessor == wanted then
        return e, false
      end
    end

    if not CHAINED[tokens[#tokens]] then
      break
    end

    table.remove(tokens)
  end

  local wanted = table.concat(tokens, '.')

  for _, e in ipairs(model.entries) do
    if vim.startswith(e.accessor, wanted .. '.') then
      return nil, true
    end
  end

  return nil, vim.list_contains({ name, name .. '.bundles', name .. '.plugins', name .. '.versions' }, wanted)
end

---The names of every declared catalog.
---@param set java-tools.catalog.Set
---@return string[]
function M.names_of(set)
  local out = vim.tbl_keys(set.models)

  vim.list_extend(out, vim.tbl_keys(set.opaque))

  return out
end

return M
