---@mod java-tools.java.properties bean properties of project types
---
---@brief [[
---What a Java bean offers to code that maps, binds or reads it by property name: which
---properties can be read and which can be written, with their types and where they are
---declared. Accessors count as the compiler sees them, so Lombok's `@Getter`, `@Setter`,
---`@Data`, `@Value` and `@Builder` give properties without any method in the source.
---
---Readable: record components, public fields, getters (`getX`, `isX` for booleans) and
---the same of supertypes in the project.
---
---Writable: record components, public fields, setters, the parameters of the constructor
---a mapper would call, the methods of a hand-written builder, and getters that return a
---collection or a map, which mappers fill in place.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.java.Property
---@field name string
---@field type string
---@field path string File of the accessor or field.
---@field row integer
---@field col integer
---@field call? string Method that reads it (`getName`, `isActive`, a record's `name`), none for a public field.
---@field via? 'ctor'|'builder'|'setter'|'field'|'getter' How it is written: constructor parameter, builder method,
--- setter, public field, or a getter whose collection is filled in place.
---@field index? integer Position among constructor parameters.

---@class java-tools.java.TypeEntry
---@field type java-tools.java.Type
---@field file java-tools.java.File
---@field path string

-- Supertypes that add no properties, so a type extending only these is fully known.
local PLAIN = { Object = true, Serializable = true, Cloneable = true, Comparable = true, Record = true, Enum = true }

local GETTERS = { 'Getter', 'Data', 'Value' }
local SETTERS = { 'Setter', 'Data' }
local ALL_ARGS = { 'Value', 'AllArgsConstructor', 'Builder', 'SuperBuilder' }
local REQUIRED = { 'Data', 'RequiredArgsConstructor' }

---The declaration a type name refers to, as written in `file`. A name several files
---declare is told apart by how it was written, the file's imports and its package.
---@param model java-tools.index.Model
---@param ty string Type as written, generics and qualifier allowed.
---@param file? java-tools.java.File Where the name was written.
---@return java-tools.java.TypeEntry|nil
function M.resolve(model, ty, file)
  local found = model.types[scanner.simple(ty)]

  if not found then
    return nil
  end

  if #found == 1 then
    return found[1]
  end

  local written = ty:match('^([%w_.$]+)')

  for _, entry in ipairs(found) do
    if entry.type.qualified == written then
      return entry
    end
  end

  for _, imp in ipairs(file and file.imports or {}) do
    for _, entry in ipairs(found) do
      if entry.type.qualified == imp then
        return entry
      end
    end
  end

  for _, entry in ipairs(found) do
    if file and entry.file.package == file.package then
      return entry
    end
  end
end

---The type and its supertypes in the project, nearest first. `complete` is false when a
---supertype is not in the project, so properties may exist that the index cannot see.
---@param model java-tools.index.Model
---@param entry java-tools.java.TypeEntry
---@return java-tools.java.TypeEntry[] chain, boolean complete
function M.chain(model, entry)
  local out, seen, complete = {}, {}, true
  local queue = { entry }

  while #queue > 0 do
    local cur = table.remove(queue, 1)

    if not seen[cur.type] then
      seen[cur.type] = true
      out[#out + 1] = cur

      for _, parent in ipairs(vim.list_extend(vim.list_slice(cur.type.extends), cur.type.implements)) do
        local resolved = M.resolve(model, parent, cur.file)

        if resolved then
          queue[#queue + 1] = resolved
        elseif not PLAIN[scanner.simple(parent)] then
          complete = false
        end
      end
    end
  end

  return out, complete
end

---Name of the property a method reads or writes, or nil when it is not an accessor.
---`getURL` is `URL`, as Java's own convention says: two capitals in a row stay.
---@param m java-tools.java.Method
---@param verb 'get'|'set'
---@return string|nil
local function accessor(m, verb)
  if m.constructor or m.modifiers.static or m.modifiers.private or m.modifiers.protected then
    return nil
  end

  local name

  if verb == 'set' then
    name = #m.params == 1 and m.name:match('^set(%u[%w_]*)$')
  elseif #m.params == 0 and m.type and m.type ~= 'void' then
    local flag = m.type == 'boolean' or m.type == 'Boolean'
    name = m.name:match('^get(%u[%w_]*)$') or (flag and m.name:match('^is(%u[%w_]*)$'))
  end

  if not name or name == 'Class' then
    return nil
  end

  return name:sub(2, 2):match('%u') and name or util.lower_first(name)
end

---The name of the getter Lombok writes for a field.
---@param f java-tools.java.Field
---@return string
local function getter_call(f)
  return (f.type == 'boolean' and 'is' or 'get') .. util.upper_first(f.name)
end

---A list that remembers names, so the nearest declaration of a property wins.
---@return java-tools.java.Property[] list, java-tools.java.AddProperty add
local function collector()
  local list, seen = {}, {}

  return list,
    function(name, ty, path, at, extra)
      if not seen[name] then
        seen[name] = true
        local p = { name = name, type = ty, path = path, row = at.row, col = at.col }
        list[#list + 1] = extra and vim.tbl_extend('error', p, extra) or p
      end
    end
end

---@alias java-tools.java.AddProperty fun(name: string, ty: string, path: string, at: table, extra?: table)

---Properties a type reads.
---@param model java-tools.index.Model
---@param entry java-tools.java.TypeEntry
---@return java-tools.java.Property[]
function M.read(model, entry)
  local list, add = collector()

  for _, e in ipairs((M.chain(model, entry))) do
    local t = e.type
    local lombok = scanner.find_any(t.annotations, GETTERS)

    for _, c in ipairs(t.components) do
      add(c.name, c.type, e.path, c, { call = c.name })
    end

    for _, f in ipairs(t.fields) do
      if not f.modifiers.static and (f.modifiers.public or lombok or scanner.find(f.annotations, 'Getter')) then
        add(f.name, f.type, e.path, f, { call = not f.modifiers.public and getter_call(f) or nil })
      end
    end

    for _, m in ipairs(t.methods) do
      local name = accessor(m, 'get')

      if name then
        add(name, m.type, e.path, m, { call = m.name })
      end
    end
  end

  return list
end

---Whether a final field is given its value where it is declared, so nothing can set it.
---@param text string
---@param f java-tools.java.Field
---@return boolean
local function initialized(text, f)
  return f.modifiers.final and text:find('^[%w_$]+%s*=[^=]', f.s) ~= nil
end

---How a field is written, given the Lombok annotations around it, or nil when it cannot be.
---@param e java-tools.java.TypeEntry
---@param f java-tools.java.Field
---@param text string Source of the file, to tell final fields that already have a value.
---@return 'ctor'|'setter'|'field'|nil
local function field_via(e, f, text)
  local t = e.type
  local open = not f.modifiers.final

  if f.modifiers.static then
    return nil
  elseif f.modifiers.public and open then
    return 'field'
  elseif scanner.find(f.annotations, 'Setter') or (scanner.find_any(t.annotations, SETTERS) and open) then
    return 'setter'
  elseif scanner.find_any(t.annotations, ALL_ARGS) and not initialized(text, f) then
    return 'ctor'
  elseif scanner.find_any(t.annotations, REQUIRED) and f.modifiers.final and not initialized(text, f) then
    return 'ctor'
  end
end

---Fields a Lombok annotation on the type or the field lets a mapper set.
---@param e java-tools.java.TypeEntry
---@param add java-tools.java.AddProperty
local function lombok_fields(e, add)
  local t = e.type
  local text = util.file_text(e.path) or ''
  local index = 0

  for _, f in ipairs(t.fields) do
    local via = field_via(e, f, text)

    if via == 'ctor' then
      index = index + 1
    end

    if via then
      local call = via == 'setter' and 'set' .. util.upper_first(f.name) or nil
      add(f.name, f.type, e.path, f, { via = via, call = call, index = index })
    end
  end
end

---The constructor a mapper calls, when it builds the object through one.
---@param t java-tools.java.Type
---@return java-tools.java.Method|nil
local function constructor(t)
  local public = {}

  for _, m in ipairs(t.methods) do
    if m.constructor then
      if scanner.find(m.annotations, 'Default') then
        return m
      elseif #m.params == 0 then
        return nil
      elseif not m.modifiers.private and not m.modifiers.protected then
        public[#public + 1] = m
      end
    end
  end

  return #public == 1 and public[1] or nil
end

---Methods of the builder a type hands out through a static `builder()`.
---@param model java-tools.index.Model
---@param e java-tools.java.TypeEntry
---@param add java-tools.java.AddProperty
local function builder_methods(model, e, add)
  for _, m in ipairs(e.type.methods) do
    local factory = m.name == 'builder' and m.modifiers.static and #m.params == 0 and m.type
    local builder = factory and M.resolve(model, m.type, e.file)

    if builder then
      for _, b in ipairs(builder.type.methods) do
        if #b.params == 1 and not b.modifiers.static and not b.modifiers.private and b.name ~= 'build' then
          add(b.name, b.params[1].type, builder.path, b, { via = 'builder', call = b.name })
        end
      end
    end
  end
end

---Properties a type can be given a value for.
---@param model java-tools.index.Model
---@param entry java-tools.java.TypeEntry
---@return java-tools.java.Property[]
function M.write(model, entry)
  local list, add = collector()

  for _, e in ipairs((M.chain(model, entry))) do
    local t = e.type

    for i, c in ipairs(t.components) do
      add(c.name, c.type, e.path, c, { via = 'ctor', index = i })
    end

    lombok_fields(e, add)
    builder_methods(model, e, add)

    for _, m in ipairs(t.methods) do
      local name = accessor(m, 'set')

      if name then
        add(name, m.params[1].type, e.path, m, { via = 'setter', call = m.name })
      end
    end

    local ctor = constructor(t)

    for i, p in ipairs(ctor and ctor.params or {}) do
      add(p.name, p.type, e.path, ctor, { via = 'ctor', index = i })
    end
  end

  -- A getter returning a collection or map is filled in place when there is no setter.
  for _, p in ipairs(M.read(model, entry)) do
    if scanner.is_collection(p.type) and not p.type:match('%[%]$') then
      add(p.name, p.type, p.path, p, { via = 'getter', call = p.call })
    end
  end

  return list
end

---The property named `name` in a list.
---@param list java-tools.java.Property[]
---@param name string
---@return java-tools.java.Property|nil
function M.find(list, name)
  for _, p in ipairs(list) do
    if p.name == name then
      return p
    end
  end
end

---Where a property is declared: its field when there is one, else its accessor.
---@param model java-tools.index.Model
---@param entry java-tools.java.TypeEntry
---@param name string
---@return { path: string, row: integer, col: integer }|nil
function M.locate(model, entry, name)
  local nearest

  for _, e in ipairs((M.chain(model, entry))) do
    for _, f in ipairs(e.type.fields) do
      if f.name == name and not f.modifiers.static then
        return { path = e.path, row = f.row, col = f.col }
      end
    end

    for _, m in ipairs(e.type.methods) do
      if not nearest and (accessor(m, 'get') == name or accessor(m, 'set') == name) then
        nearest = { path = e.path, row = m.row, col = m.col }
      end
    end
  end

  return nearest
end

return M
