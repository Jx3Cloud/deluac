---@mod java-tools.tools.spring.modulith.model application modules
---
---@brief [[
---The modules Spring Modulith sees, worked out the same way it does: each direct
---subpackage of the @SpringBootApplication (or @Modulithic) package is a module. Its
---root package is its API; subpackages are internal unless a package-info.java or a
---type marks them @NamedInterface. @ApplicationModule on the module's package-info or
---on a type in its root package sets a display name, allowed dependencies and OPEN.
---
---Built from the project index, so it costs a walk over types already in memory and
---a look at the package-info files.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.modulith.TypeRef
---@field name string Simple name.
---@field package string
---@field path string
---@field row integer
---@field col integer

---@class java-tools.modulith.Module
---@field name string
---@field package string
---@field dir string
---@field display? string
---@field allowed? string[] allowedDependencies, as written: `orders` or `orders::spi`.
---@field open boolean
---@field api java-tools.modulith.TypeRef[]
---@field internal java-tools.modulith.TypeRef[]
---@field interfaces table<string, { packages: table<string, boolean>, types: java-tools.modulith.TypeRef[] }>
---@field uses table<string, boolean> Modules its code refers to.

---@class java-tools.modulith.Structure
---@field base string The application's package.
---@field app java-tools.modulith.TypeRef
---@field modules table<string, java-tools.modulith.Module>
---@field names string[] Sorted module names.

local cache = setmetatable({}, { __mode = 'k' })

---Module settings from the text of an @ApplicationModule annotation's arguments.
---@param args string
---@return { display?: string, allowed?: string[], open: boolean }
function M.parse_args(args)
  local out = { open = args:match('type%s*=%s*[%w_.]*OPEN') ~= nil }
  out.display = args:match('displayName%s*=%s*"([^"]*)"')

  local list = args:match('allowedDependencies%s*=%s*(%b{})') or args:match('allowedDependencies%s*=%s*("[^"]*")')

  if list then
    out.allowed = {}

    for dep in list:gmatch('"([^"]*)"') do
      table.insert(out.allowed, vim.trim(dep))
    end
  end

  return out
end

---The package declared at the top of a package-info.java, with its annotations.
---@param text string
---@return string|nil package, string annotations
local function package_info(text)
  local head, pkg = text:match('^(.-)package%s+([%w_.]+)%s*;')
  return pkg, head or ''
end

---@param model java-tools.index.Model
---@return java-tools.modulith.TypeRef|nil app, string|nil base
local function find_app(model)
  for name, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      local anns = entry.type.annotations

      if
        entry.path:find('/src/main/', 1, true)
        and entry.file.package
        and scanner.find_any(anns, { 'Modulithic', 'SpringBootApplication' })
      then
        local ref =
          { name = name, package = entry.file.package, path = entry.path, row = entry.type.row, col = entry.type.col }
        return ref, entry.file.package
      end
    end
  end
end

---@param base string
---@param pkg string|nil
---@return string|nil module, string|nil rest Subpackage below the module root, '' for the root.
function M.split(base, pkg)
  if not pkg or not vim.startswith(pkg, base .. '.') then
    return nil
  end

  local tail = pkg:sub(#base + 2)
  local name = tail:match('^[%w_]+')

  return name, tail:sub(#name + 2)
end

---@param ref java-tools.modulith.TypeRef
---@param mod java-tools.modulith.Module
---@param iface string
local function expose(mod, iface, ref)
  mod.interfaces[iface] = mod.interfaces[iface] or { packages = {}, types = {} }
  table.insert(mod.interfaces[iface].types, ref)
end

---Reads package-info.java files under a module: its own settings, and subpackages
---it names as interfaces.
---@param mod java-tools.modulith.Module
local function read_package_infos(mod)
  if not util.is_dir(mod.dir) then
    return
  end

  local found = vim.fs.find('package-info.java', { path = mod.dir, type = 'file', limit = math.huge })

  for _, path in ipairs(found) do
    local pkg, head = package_info(util.file_text(path) or '')

    if pkg == mod.package then
      local am = head:match('@[%w_.]*ApplicationModule%s*(%b())')
        or (head:match('@[%w_.]*ApplicationModule%f[^%w_]') and '')

      if am then
        local settings = M.parse_args(am)
        mod.display, mod.allowed, mod.open = settings.display, settings.allowed, settings.open
      end
    end

    local ni = head:match('@[%w_.]*NamedInterface%s*(%b())') or (head:match('@[%w_.]*NamedInterface%f[^%w_]') and '')

    if pkg and ni then
      local iface = ni:match('"([^"]*)"') or pkg:match('([%w_]+)$')
      mod.interfaces[iface] = mod.interfaces[iface] or { packages = {}, types = {} }
      mod.interfaces[iface].packages[pkg] = true
    end
  end
end

---The modules of the project the index describes, or nil without an application class.
---@param model java-tools.index.Model
---@return java-tools.modulith.Structure|nil
function M.of(model)
  if cache[model] ~= nil then
    return cache[model] or nil
  end

  local app, base = find_app(model)

  if not app or not base then
    cache[model] = false
    return nil
  end

  local src = app.path:sub(1, #app.path - #(base:gsub('%.', '/') .. '/' .. vim.fs.basename(app.path)) - 1)
  local modules = {}
  local seen = {}

  for name, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      local pkg = entry.file.package
      local mod_name, rest = M.split(base, pkg)
      local key = entry.path .. '#' .. name

      if mod_name and entry.path:find('/src/main/', 1, true) and not seen[key] then
        seen[key] = true

        local mod = modules[mod_name]

        if not mod then
          mod = {
            name = mod_name,
            package = base .. '.' .. mod_name,
            dir = vim.fs.joinpath(src, (base:gsub('%.', '/')), mod_name),
            open = false,
            api = {},
            internal = {},
            interfaces = {},
            uses = {},
          }
          modules[mod_name] = mod
        end

        local ref = { name = name, package = pkg, path = entry.path, row = entry.type.row, col = entry.type.col }
        local am = scanner.find(entry.type.annotations, 'ApplicationModule')

        if am and rest == '' then
          mod.display = scanner.arg_string(am, 'displayName')
          mod.open = (scanner.arg_text(am, 'type') or ''):match('OPEN') ~= nil

          if am.args.allowedDependencies then
            mod.allowed = scanner.arg_strings(am, 'allowedDependencies')
          end
        end

        local ni = scanner.find(entry.type.annotations, 'NamedInterface')

        if ni then
          expose(mod, scanner.arg_string(ni) or scanner.arg_string(ni, 'name') or name, ref)
        end

        table.insert(rest == '' and mod.api or mod.internal, ref)
      end
    end
  end

  for _, mod in pairs(modules) do
    read_package_infos(mod)

    -- Types in packages a package-info names as interfaces, or marked themselves,
    -- are exposed, not internal.
    local exposed = {}

    for _, iface in pairs(mod.interfaces) do
      for _, ref in ipairs(mod.internal) do
        if iface.packages[ref.package] then
          table.insert(iface.types, ref)
        end
      end

      for _, ref in ipairs(iface.types) do
        exposed[ref] = true
      end
    end

    mod.internal = vim.tbl_filter(function(ref)
      return not exposed[ref]
    end, mod.internal)

    for _, list in ipairs { mod.api, mod.internal } do
      table.sort(list, function(a, b)
        return a.package .. '.' .. a.name < b.package .. '.' .. b.name
      end)
    end
  end

  local names = vim.tbl_keys(modules)
  table.sort(names)

  local structure = { base = base, app = app, modules = modules, names = names }
  cache[model] = structure

  return structure
end

---The module and interface a type of another module is reached through, or nil
---when the reference breaks encapsulation.
---@param mod java-tools.modulith.Module
---@param pkg string Package of the referenced type.
---@param name string Simple name of the referenced type, or `*`.
---@return string|nil interface `''` for the API, the interface name otherwise.
function M.exposed_as(mod, pkg, name)
  if mod.open or pkg == mod.package then
    return ''
  end

  for iface_name, iface in pairs(mod.interfaces) do
    if iface.packages[pkg] then
      return iface_name
    end

    for _, ref in ipairs(iface.types) do
      if ref.package == pkg and ref.name == name then
        return iface_name
      end
    end
  end
end

---Whether `from` may depend on `to` through `iface`, given its allowedDependencies.
---@param from java-tools.modulith.Module
---@param to string
---@param iface string `''` for the API.
---@return boolean
function M.allowed(from, to, iface)
  if not from.allowed then
    return true
  end

  for _, dep in ipairs(from.allowed) do
    local m, i = dep:match('^([^:]+)::(.+)$')

    if dep == to or (m == to and (i == '*' or i == iface)) then
      return true
    end
  end

  return false
end

return M
