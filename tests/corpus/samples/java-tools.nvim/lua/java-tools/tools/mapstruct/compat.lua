---@mod java-tools.tools.mapstruct.compat what MapStruct can convert by itself
---
---@brief [[
---Decides whether the processor would refuse to map one property type to another. It
---only says yes for shapes that never convert: a plain value to a bean, a collection to
---a plain value or a bean, a collection to a map. Everything else is left alone, since
---the processor converts primitives and wrappers, strings and numbers, enums and dates,
---collections of mappable elements and beans of any shape (by generating a method),
---and a project can add its own conversions.
---
---A conversion the mapper declares, or one a `uses` mapper does, covers the pair.
---@brief ]]

local properties = require('java-tools.java.properties')
local scanner = require('java-tools.java.scanner')

local M = {}

-- Plain values by what they convert to: numbers to numbers, anything to and from a string.
local GROUPS = {
  boolean = 'bool',
  Boolean = 'bool',
  char = 'char',
  Character = 'char',
  String = 'string',
  UUID = 'uuid',
  BigDecimal = 'number',
  BigInteger = 'number',
}

for _, name in ipairs { 'byte', 'short', 'int', 'long', 'float', 'double' } do
  GROUPS[name] = 'number'
end

for _, name in ipairs { 'Byte', 'Short', 'Integer', 'Long', 'Float', 'Double' } do
  GROUPS[name] = 'number'
end

for _, name in ipairs { 'Date', 'Calendar', 'Instant', 'LocalDate', 'LocalDateTime', 'LocalTime' } do
  GROUPS[name] = name
end

GROUPS.ZonedDateTime = 'ZonedDateTime'
GROUPS.OffsetDateTime = 'OffsetDateTime'

local LISTS = {
  List = true,
  Set = true,
  Collection = true,
  SortedSet = true,
  Iterable = true,
  ArrayList = true,
  LinkedList = true,
  HashSet = true,
  LinkedHashSet = true,
  TreeSet = true,
}

local MAPS = { Map = true, HashMap = true, LinkedHashMap = true, TreeMap = true, SortedMap = true }

-- Pairs of kinds that never convert.
local NEVER = {
  scalar = { bean = true, list = true },
  bean = { scalar = true, list = true },
  list = { scalar = true, bean = true, map = true },
  map = { list = true },
}

---A type without whitespace, so `Map<String, Job>` and `Map<String,Job>` are one.
---@param ty string
---@return string
function M.normalize(ty)
  return (ty:gsub('%s+', ''))
end

---Whether a type is a plain value, a bean, a collection or a map, with the type of what
---it holds, or nil when it is none of them or unknown.
---@param model java-tools.index.Model
---@param ty string
---@param path? string File the type is written in.
---@return 'scalar'|'bean'|'list'|'map'|nil kind, string|nil element
function M.kind(model, ty, path)
  if ty:match('%[%]$') then
    return 'list', (ty:gsub('%[%]$', ''))
  end

  local raw, args = scanner.type_args(ty)
  local name = scanner.simple(raw)

  if GROUPS[name] then
    return 'scalar'
  elseif LISTS[name] then
    return 'list', args[1]
  elseif MAPS[name] then
    return 'map', args[2]
  end

  local entry = properties.resolve(model, ty, path and model.files[path])

  if not entry then
    return nil
  end

  if entry.type.kind == 'enum' then
    return 'scalar'
  end

  return (entry.type.kind == 'class' or entry.type.kind == 'record') and 'bean' or nil
end

---Whether a conversion is declared for the pair.
---@param converters { source: string, target: string }[]
---@param from string
---@param to string
---@return boolean
local function covered(converters, from, to)
  for _, c in ipairs(converters) do
    if c.source == from and c.target == to then
      return true
    end
  end

  return false
end

---Whether the processor would fail to map `from` to `to` with no conversion of its own.
---@param model java-tools.index.Model
---@param mapper { open: boolean, converters: { source: string, target: string }[] }
---@param from { type: string, path: string }
---@param to { type: string, path: string }
---@return boolean
function M.unconvertible(model, mapper, from, to)
  if mapper.open or covered(mapper.converters, M.normalize(from.type), M.normalize(to.type)) then
    return false
  end

  local source, source_inner = M.kind(model, from.type, from.path)
  local target, target_inner = M.kind(model, to.type, to.path)

  if not source or not target then
    return false
  end

  if source == target then
    local inner_from = { type = source_inner, path = from.path }
    local inner_to = { type = target_inner, path = to.path }

    return source_inner ~= nil and target_inner ~= nil and M.unconvertible(model, mapper, inner_from, inner_to)
  end

  return NEVER[source][target] == true
end

---Whether a type is a plain value, with what it converts to: its own name for dates, `enum`
---for the project's enums, `string`, `number` and so on.
---@param model java-tools.index.Model
---@param ty string
---@param path? string
---@return string|nil
local function group(model, ty, path)
  local name = scanner.simple(ty)

  if GROUPS[name] then
    return GROUPS[name]
  end

  local entry = M.kind(model, ty, path) == 'scalar' and properties.resolve(model, ty, path and model.files[path])

  return entry and 'enum' or nil
end

---Whether the processor is sure to map `from` to `to` on its own. Narrower than "not
---unconvertible": a pair it is not sure of is left out, for code that has to compile.
---@param model java-tools.index.Model
---@param from { type: string, path: string }
---@param to { type: string, path: string }
---@return boolean
function M.mappable(model, from, to)
  if M.normalize(from.type) == M.normalize(to.type) then
    return true
  end

  local source, source_inner = M.kind(model, from.type, from.path)
  local target, target_inner = M.kind(model, to.type, to.path)

  if source ~= target or not source then
    return false
  elseif source == 'list' then
    return source_inner ~= nil
      and target_inner ~= nil
      and M.mappable(model, { type = source_inner, path = from.path }, { type = target_inner, path = to.path })
  elseif source == 'bean' then
    return true
  elseif source == 'map' then
    return false
  end

  local a, b = group(model, from.type, from.path), group(model, to.type, to.path)

  return a == 'enum' and b == 'enum' or a == 'string' or b == 'string' or a == 'number' and b == 'number'
end

return M
