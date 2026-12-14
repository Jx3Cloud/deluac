---@mod java-tools.tools.mapstruct.plan how one type maps to another
---
---@brief [[
---Works out, for a pair of types, which target property each source property fills:
---the same name when the types match or convert, a close name where one is obviously
---meant (for MapStruct, which says so in a `@Mapping`), and the properties nothing fills.
---Hand-written mappers only take what plain Java can do: the same type, boxing, and
---a mapper the project already has for a nested type.
---@brief ]]

local compat = require('java-tools.tools.mapstruct.compat')
local names = require('java-tools.tools.mapstruct.names')
local properties = require('java-tools.java.properties')
local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

local BOXES = {
  int = 'Integer',
  long = 'Long',
  double = 'Double',
  float = 'Float',
  boolean = 'Boolean',
  short = 'Short',
  byte = 'Byte',
  char = 'Character',
}

---@class java-tools.mapstruct.Converter
---@field owner java-tools.java.Type
---@field name string
---@field static boolean

---@class java-tools.mapstruct.Assignment
---@field target java-tools.java.Property
---@field source java-tools.java.Property
---@field renamed boolean The names differ and the source was guessed.
---@field converter? java-tools.mapstruct.Converter A project mapper that converts the nested type.

---@class java-tools.mapstruct.Direction
---@field from java-tools.java.TypeEntry
---@field to java-tools.java.TypeEntry
---@field assigned java-tools.mapstruct.Assignment[]
---@field left java-tools.java.Property[] Target properties nothing fills.
---@field targets java-tools.java.Property[] Every target property, in declaration order.

---A method of the project that turns a `from` into a `to`, like `AddressMapper.toDto`.
---@param model java-tools.index.Model
---@param from string
---@param to string
---@return java-tools.mapstruct.Converter|nil
function M.converter(model, from, to)
  local want_from, want_to = scanner.simple(from), scanner.simple(to)

  for _, entries in pairs(model.types) do
    for _, e in ipairs(entries) do
      local bean = scanner.find_any(e.type.annotations, { 'Component', 'Service', 'Mapper' })

      for _, m in ipairs(e.type.methods) do
        local fits = not m.constructor
          and not m.modifiers.private
          and #m.params == 1
          and m.type
          and scanner.simple(m.params[1].type) == want_from
          and scanner.simple(m.type) == want_to

        if fits and (m.modifiers.static or bean) and e.type.kind ~= 'enum' then
          return { owner = e.type, name = m.name, static = m.modifiers.static == true }
        end
      end
    end
  end
end

---Whether plain Java copies the value as it is, or boxes it.
---@param from string
---@param to string
---@return boolean
local function plain_copy(from, to)
  return compat.normalize(from) == compat.normalize(to) or BOXES[from] == to
end

---Which source property fills a target property, and how.
---@param model java-tools.index.Model
---@param style 'mapstruct'|'plain'
---@param t java-tools.java.Property
---@param read java-tools.java.Property[]
---@param taken table<string, boolean> Source properties already used by name.
---@return java-tools.mapstruct.Assignment|nil
local function assignment(model, style, t, read, taken)
  local s = properties.find(read, t.name)
  local renamed = false

  if not s and style == 'mapstruct' then
    local free = vim.tbl_filter(function(p)
      return not taken[p.name]
    end, read)

    local guess = names.closest(
      t.name,
      vim.tbl_map(function(p)
        return p.name
      end, free)
    )

    s = guess and properties.find(read, guess)
    renamed = s ~= nil
  end

  if not s then
    return nil
  end

  local from, to = { type = s.type, path = s.path }, { type = t.type, path = t.path }

  if style == 'mapstruct' then
    return compat.mappable(model, from, to) and { target = t, source = s, renamed = renamed } or nil
  end

  if plain_copy(s.type, t.type) then
    return { target = t, source = s, renamed = false }
  end

  local converter = compat.kind(model, s.type, s.path) == 'bean' and M.converter(model, s.type, t.type)

  return converter and { target = t, source = s, renamed = false, converter = converter } or nil
end

---The plan for filling `to` from `from`.
---@param model java-tools.index.Model
---@param from java-tools.java.TypeEntry
---@param to java-tools.java.TypeEntry
---@param style 'mapstruct'|'plain'
---@return java-tools.mapstruct.Direction
function M.direction(model, from, to, style)
  local read = properties.read(model, from)
  local plan = { from = from, to = to, assigned = {}, left = {} }
  local writable = vim.tbl_filter(function(p)
    return p.via ~= 'getter' or style == 'mapstruct'
  end, properties.write(model, to))

  plan.targets = writable

  -- Same names first, so a guessed name never takes a property that has its own match.
  local taken = {}

  for _, t in ipairs(writable) do
    taken[t.name] = properties.find(read, t.name) ~= nil
  end

  for _, t in ipairs(writable) do
    local a = assignment(model, style, t, read, taken)

    if a then
      taken[a.source.name] = true
      plan.assigned[#plan.assigned + 1] = a
    else
      plan.left[#plan.left + 1] = t
    end
  end

  return plan
end

---`persons` for `person`, `entities` for `entity`.
---@param word string
---@return string
function M.plural(word)
  if word:match('[^aeiou]y$') then
    return word:sub(1, -2) .. 'ies'
  elseif word:match('[sx]$') or word:match('[sc]h$') then
    return word .. 'es'
  end

  return word .. 's'
end

---Names of the methods and parameters of a mapper between an entity-like source and a target.
---@param source java-tools.java.Type
---@param target java-tools.java.Type
---@return { forward: string, back: string, update: string, source_var: string, target_var: string }
function M.names(source, target)
  local dto = target.name:match('Dto$') ~= nil
  local entity = scanner.find(source.annotations, 'Entity') ~= nil

  return {
    forward = dto and 'toDto' or 'to' .. target.name,
    back = entity and 'toEntity' or 'to' .. source.name,
    update = 'update' .. (entity and 'Entity' or source.name),
    source_var = util.lower_first(source.name),
    target_var = dto and 'dto' or util.lower_first(target.name),
  }
end

return M
