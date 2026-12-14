---@mod java-tools.java.index.attribute Entity attributes
---
---@brief [[
---Reads the JPA mapping of one field: kind, column, nullability, relation and the
---other attributes the tools care about.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.index.Attribute
---@field name string
---@field type string
---@field target string Element type, simple name. For relations, the target entity.
---@field kind 'id'|'basic'|'relation'|'embedded'|'version'|'transient'
---@field relation? 'ManyToOne'|'OneToMany'|'OneToOne'|'ManyToMany'|'ElementCollection'
---@field mapped_by? string
---@field column? string Column name, or the join column for owning relations.
---@field column_explicit? boolean
---@field nullable? boolean
---@field length? integer
---@field precision? integer
---@field scale? integer
---@field unique? boolean
---@field collection boolean
---@field enum_string? boolean
---@field lob? boolean
---@field generated? string
---@field join_table? string
---@field field java-tools.java.Field
---@field path string
---@field owner string Entity or superclass that declares it.

local RELATIONS = { ManyToOne = true, OneToMany = true, OneToOne = true, ManyToMany = true, ElementCollection = true }

---Spring's default physical naming: `orderLine` becomes `order_line`.
---@param name string
---@return string
function M.physical(name)
  return util.snake(name)
end

---@param field java-tools.java.Field
---@param path string
---@param owner string
---@return java-tools.index.Attribute|nil
function M.attribute(field, path, owner)
  local anns = field.annotations

  if field.modifiers.static then
    return nil
  end

  local a = {
    name = field.name,
    type = field.type,
    target = scanner.element(field.type),
    kind = 'basic',
    collection = scanner.is_collection(field.type),
    field = field,
    path = path,
    owner = owner,
  }

  if field.modifiers.transient or scanner.find(anns, 'Transient') then
    a.kind = 'transient'
  end

  if scanner.find(anns, 'Id') or scanner.find(anns, 'EmbeddedId') then
    a.kind = 'id'
  end

  if scanner.find(anns, 'Version') then
    a.kind = 'version'
  end

  if scanner.find(anns, 'Embedded') then
    a.kind = 'embedded'
  end

  local gen = scanner.find(anns, 'GeneratedValue')

  if gen then
    a.generated = scanner.arg_text(gen, 'strategy') or 'AUTO'
  end

  for rel in pairs(RELATIONS) do
    local r = scanner.find(anns, rel)

    if r then
      a.kind = 'relation'
      a.relation = rel
      a.mapped_by = scanner.arg_string(r, 'mappedBy')
      local target_entity = scanner.arg_text(r, 'targetEntity')

      if target_entity then
        a.target = target_entity:gsub('%.class$', ''):match('([%w_$]+)$')
      end
    end
  end

  local col = scanner.find(anns, 'Column')
  local join = scanner.find(anns, 'JoinColumn')

  if a.kind == 'relation' then
    if join and scanner.arg_string(join, 'name') then
      a.column = scanner.arg_string(join, 'name')
      a.column_explicit = true
    elseif (a.relation == 'ManyToOne' or a.relation == 'OneToOne') and not a.mapped_by then
      a.column = M.physical(field.name) .. '_id'
    end

    local jt = scanner.find(anns, 'JoinTable')

    if jt then
      a.join_table = scanner.arg_string(jt, 'name')
    end

    if join then
      local nullable = scanner.arg_text(join, 'nullable')
      a.nullable = nullable ~= 'false'
    end
  elseif a.kind ~= 'transient' and a.kind ~= 'embedded' then
    local name = col and scanner.arg_string(col, 'name')
    a.column = name or M.physical(field.name)
    a.column_explicit = name ~= nil

    if col then
      a.nullable = scanner.arg_text(col, 'nullable') ~= 'false'
      a.unique = scanner.arg_text(col, 'unique') == 'true'
      a.length = tonumber(scanner.arg_text(col, 'length') or '')
      a.precision = tonumber(scanner.arg_text(col, 'precision') or '')
      a.scale = tonumber(scanner.arg_text(col, 'scale') or '')
    end
  end

  if scanner.find(anns, 'NotNull') or scanner.find(anns, 'NonNull') then
    a.nullable = false
  end

  local enumerated = scanner.find(anns, 'Enumerated')

  if enumerated then
    local v = enumerated.args.value and enumerated.args.value.value
    a.enum_string = type(v) == 'string' and v:find('STRING') ~= nil
  end

  if scanner.find(anns, 'Lob') then
    a.lob = true
  end

  return a
end

return M
