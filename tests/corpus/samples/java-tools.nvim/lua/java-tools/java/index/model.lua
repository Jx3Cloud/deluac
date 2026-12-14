---@mod java-tools.java.index.model Project model
---
---@brief [[
---Derives what a project declares from its scanned files: entities, repositories,
---controllers with their request mappings, beans and @ConfigurationProperties classes.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local attribute = require('java-tools.java.index.attribute')
local place = require('java-tools.java.index.place')
local repositories = require('java-tools.java.index.repositories')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.index.Entity
---@field name string JPQL entity name.
---@field class string Simple class name.
---@field qualified string
---@field table string
---@field table_explicit boolean
---@field kind 'entity'|'mapped_superclass'|'embeddable'
---@field attributes java-tools.index.Attribute[] Own and inherited.
---@field by_name table<string, java-tools.index.Attribute>
---@field id? java-tools.index.Attribute
---@field type java-tools.java.Type
---@field path string
---@field file java-tools.java.File
---@field superclass? string

---@class java-tools.index.Mapping
---@field verb string GET, POST, ... or ANY
---@field path string Full path, class prefix included.
---@field method java-tools.java.Method
---@field type java-tools.java.Type
---@field path_file string
---@field rest boolean Returns a body, not a view.
---@field views string[]

---@class java-tools.index.Bean
---@field name string
---@field type string Simple type name.
---@field kind string Component, Service, Repository, Controller, Configuration, Bean, ...
---@field path string
---@field at { row: integer, col: integer } The declaration. `row` and `col` follow it.
---@field row integer
---@field col integer

---@class java-tools.index.Model
---@field files table<string, java-tools.java.File> By path.
---@field types table<string, { type: java-tools.java.Type, file: java-tools.java.File, path: string }[]>
---By simple name.
---@field entities table<string, java-tools.index.Entity> By class name.
---@field entity_names table<string, java-tools.index.Entity> By JPQL name.
---@field embeddables table<string, java-tools.index.Entity>
---@field repositories java-tools.index.Repository[]
---@field mappings java-tools.index.Mapping[]
---@field controllers { type: java-tools.java.Type, path: string, rest: boolean, prefix: string[] }[]
---@field beans java-tools.index.Bean[]
---@field config_props {
---  prefix: string,
---  type: java-tools.java.Type,
---  path: string,
---  keys: { key: string, field: java-tools.java.Field }[]
---}[]

local STEREOTYPES = {
  Component = true,
  Service = true,
  Repository = true,
  Controller = true,
  RestController = true,
  Configuration = true,
  ControllerAdvice = true,
  RestControllerAdvice = true,
  SpringBootApplication = true,
  ConfigurationProperties = false,
}

local VERBS = {
  GetMapping = 'GET',
  PostMapping = 'POST',
  PutMapping = 'PUT',
  DeleteMapping = 'DELETE',
  PatchMapping = 'PATCH',
  RequestMapping = 'ANY',
}

---@param s string
---@return string
local function kebab(s)
  return (s:gsub('(%l)(%u)', '%1-%2'):gsub('(%u)(%u%l)', '%1-%2'):lower())
end

---@param path_a string
---@param path_b string
---@return string
local function join_paths(path_a, path_b)
  if path_a == '' then
    return path_b ~= '' and path_b or '/'
  end

  if path_b == '' then
    return path_a
  end

  local a = path_a:gsub('/+$', '')
  local b = path_b:gsub('^/*', '/')

  return a .. b
end

---@param idx java-tools.index.Index
---@return java-tools.index.Model
function M.compute(idx)
  local model = {
    files = {},
    types = {},
    entities = {},
    entity_names = {},
    embeddables = {},
    repositories = {},
    mappings = {},
    controllers = {},
    beans = {},
    config_props = {},
  }

  local entries = {}

  for path, entry in pairs(idx.files) do
    entries[#entries + 1] = entry
    model.files[path] = entry.file

    for _, t in ipairs(entry.file.all_types) do
      model.types[t.name] = model.types[t.name] or {}
      table.insert(model.types[t.name], { type = t, file = entry.file, path = path })
    end
  end

  table.sort(entries, function(a, b)
    return a.path < b.path
  end)

  -- Entities, mapped superclasses and embeddables.
  local raw = {}

  for _, entry in ipairs(entries) do
    for _, t in ipairs(entry.file.all_types) do
      local kind

      if scanner.find(t.annotations, 'Entity') then
        kind = 'entity'
      elseif scanner.find(t.annotations, 'MappedSuperclass') then
        kind = 'mapped_superclass'
      elseif scanner.find(t.annotations, 'Embeddable') then
        kind = 'embeddable'
      end

      if kind then
        raw[t.name] = { type = t, kind = kind, path = entry.path, file = entry.file }
      end
    end
  end

  local function own_attributes(r)
    local list = {}

    for _, f in ipairs(r.type.fields) do
      local a = attribute.attribute(f, r.path, r.type.name)

      if a then
        list[#list + 1] = a
      end
    end

    return list
  end

  for name, r in pairs(raw) do
    local attrs = {}
    local chain = {}
    local cur = r
    local guard = 0

    while cur and guard < 10 do
      table.insert(chain, 1, cur)
      local sup = cur.type.extends[1] and scanner.simple(cur.type.extends[1])
      cur = sup and raw[sup] or nil
      guard = guard + 1
    end

    for _, c in ipairs(chain) do
      vim.list_extend(attrs, own_attributes(c))
    end

    local t = r.type
    local ent = scanner.find(t.annotations, 'Entity')
    local tbl = scanner.find(t.annotations, 'Table')
    local table_name = tbl and scanner.arg_string(tbl, 'name')
    local e = {
      name = (ent and scanner.arg_string(ent, 'name')) or t.name,
      class = t.name,
      qualified = t.qualified,
      table = table_name or attribute.physical(t.name),
      table_explicit = table_name ~= nil,
      kind = r.kind,
      attributes = attrs,
      by_name = {},
      type = t,
      path = r.path,
      file = r.file,
      superclass = t.extends[1] and scanner.simple(t.extends[1]),
    }

    for _, a in ipairs(attrs) do
      e.by_name[a.name] = a

      if a.kind == 'id' and not e.id then
        e.id = a
      end
    end

    if r.kind == 'entity' then
      model.entities[name] = e
      model.entity_names[e.name] = e
    elseif r.kind == 'embeddable' then
      model.embeddables[name] = e
    else
      model.embeddables[name] = model.embeddables[name] or nil
      e.abstract = true
      model.entities[name] = model.entities[name] or nil
      model.mapped_superclasses = model.mapped_superclasses or {}
      model.mapped_superclasses[name] = e
    end
  end

  model.repositories = repositories.find(entries)

  for _, r in ipairs(model.repositories) do
    table.insert(
      model.beans,
      place.at({
        name = util.lower_first(r.type.name),
        type = r.type.name,
        kind = 'Repository',
        path = r.path,
      }, r.type)
    )
  end

  for _, entry in ipairs(entries) do
    for _, t in ipairs(entry.file.all_types) do
      -- Beans from stereotypes
      for _, a in ipairs(t.annotations) do
        if STEREOTYPES[a.name] then
          table.insert(
            model.beans,
            place.at({
              name = scanner.arg_string(a, 'value') or util.lower_first(t.name),
              type = t.name,
              kind = a.name,
              path = entry.path,
            }, t)
          )
          break
        end
      end

      -- @Bean methods
      for _, m in ipairs(t.methods) do
        local b = scanner.find(m.annotations, 'Bean')

        if b and m.type then
          table.insert(
            model.beans,
            place.at({
              name = scanner.arg_string(b, 'name') or scanner.arg_string(b, 'value') or m.name,
              type = scanner.simple(m.type),
              kind = 'Bean',
              path = entry.path,
            }, m)
          )
        end
      end

      -- Controllers and request mappings
      local rest = scanner.find(t.annotations, 'RestController') ~= nil
      local ctrl = rest or scanner.find(t.annotations, 'Controller') ~= nil

      if ctrl then
        local class_rm = scanner.find(t.annotations, 'RequestMapping')
        local prefixes = class_rm and scanner.arg_strings(class_rm, 'value') or {}

        if class_rm and #prefixes == 0 then
          prefixes = scanner.arg_strings(class_rm, 'path')
        end

        if #prefixes == 0 then
          prefixes = { '' }
        end

        local class_body = scanner.find(t.annotations, 'ResponseBody') ~= nil
        table.insert(model.controllers, { type = t, path = entry.path, rest = rest, prefix = prefixes })

        for _, m in ipairs(t.methods) do
          for _, a in ipairs(m.annotations) do
            local verb = VERBS[a.name]

            if verb then
              if verb == 'ANY' then
                local mt = scanner.arg_text(a, 'method')

                if mt then
                  verb = (mt:match('RequestMethod%.(%u+)') or 'ANY')
                end
              end

              local paths = scanner.arg_strings(a, 'value')

              if #paths == 0 then
                paths = scanner.arg_strings(a, 'path')
              end

              if #paths == 0 then
                paths = { '' }
              end

              local method_body = rest or class_body or scanner.find(m.annotations, 'ResponseBody') ~= nil
              local returns_view = not method_body and m.type ~= nil

              for _, pre in ipairs(prefixes) do
                for _, sub in ipairs(paths) do
                  table.insert(model.mappings, {
                    verb = verb,
                    path = join_paths(pre, sub),
                    method = m,
                    type = t,
                    path_file = entry.path,
                    rest = not returns_view,
                    views = returns_view and m.returns or {},
                  })
                end
              end
            end
          end
        end
      end

      -- @ConfigurationProperties
      local cp = scanner.find(t.annotations, 'ConfigurationProperties')

      if cp then
        local prefix = scanner.arg_string(cp, 'prefix') or scanner.arg_string(cp, 'value') or ''
        local keys = {}

        for _, f in ipairs(t.fields) do
          if not f.modifiers.static then
            keys[#keys + 1] = { key = (prefix ~= '' and (prefix .. '.') or '') .. kebab(f.name), field = f }
          end
        end

        table.insert(model.config_props, { prefix = prefix, type = t, path = entry.path, keys = keys })
      end
    end
  end

  table.sort(model.mappings, function(a, b)
    if a.path == b.path then
      return a.verb < b.verb
    end

    return a.path < b.path
  end)

  table.sort(model.beans, function(a, b)
    return a.name < b.name
  end)

  return model
end

return M
