---@mod java-tools.tools.spring.beans.graph.points Injection points
---
---@brief [[
---Finds where a bean class asks for other beans: constructor parameters, Lombok
---constructors, injected fields and setters, and how each declared type is asked for.
---@brief ]]

local place = require('java-tools.java.index.place')
local scanner = require('java-tools.java.scanner')

local M = {}

local WRAPPERS = { Optional = 'optional', ObjectProvider = 'optional', Provider = 'optional' }
local MANY = { List = true, Set = true, Collection = true, Map = true, SortedSet = true }

---@return string|nil
function M.qualifier_of(anns)
  local q = scanner.find(anns, 'Qualifier') or scanner.find(anns, 'Named')
  return q and (scanner.arg_string(q, 'value') or scanner.arg_string(q))
end

---@param anns java-tools.java.Annotation[]
---@return boolean
function M.is_value(anns)
  return scanner.find(anns, 'Value') ~= nil
end

---Fills in how a declared type is asked for: through Optional, as a collection, or plain.
---@param point table
---@param ty string
function M.shape(point, ty)
  local raw, args = scanner.type_args(ty)
  local outer = scanner.simple(raw)

  point.type = ty
  point.optional = WRAPPERS[outer] ~= nil
  point.many = MANY[outer] == true or ty:match('%[%]$') ~= nil

  if (point.optional or point.many) and args[1] then
    point.simple = scanner.simple(outer == 'Map' and (args[2] or args[1]) or args[1])
  else
    point.simple = scanner.simple(ty:gsub('%[%]$', ''))
  end
end

---Injection points of one bean class.
---@param t java-tools.java.Type
---@param path string
---@return java-tools.spring.Point[]
function M.class_points(t, path)
  local points = {}

  local function add(point, ty)
    M.shape(place.at(point, point.method or point.field), ty)
    point.owner = t.name
    point.path = path
    table.insert(points, point)
  end

  local ctors = vim.tbl_filter(function(m)
    return m.constructor
  end, t.methods)

  local chosen

  if #ctors == 1 then
    chosen = ctors[1]
  else
    for _, c in ipairs(ctors) do
      if scanner.find(c.annotations, 'Autowired') then
        chosen = c
      end
    end
  end

  if chosen then
    for _, p in ipairs(chosen.params) do
      if not M.is_value(p.annotations) then
        add({
          name = p.name,
          qualifier = M.qualifier_of(p.annotations),
          how = 'constructor',
          method = chosen,
        }, p.type)
      end
    end
  elseif #ctors == 0 then
    -- Lombok writes the constructor: final fields, or all of them.
    local required = scanner.find(t.annotations, 'RequiredArgsConstructor') ~= nil
    local all = scanner.find(t.annotations, 'AllArgsConstructor') ~= nil

    for _, f in ipairs(t.fields) do
      local wanted = not f.modifiers.static and (all or (required and f.modifiers.final))

      if wanted and not M.is_value(f.annotations) then
        add({
          name = f.name,
          qualifier = M.qualifier_of(f.annotations),
          how = 'constructor',
          field = f,
        }, f.type)
      end
    end
  end

  for _, f in ipairs(t.fields) do
    local inject = scanner.find_any(f.annotations, { 'Autowired', 'Inject' })

    if inject and not M.is_value(f.annotations) then
      add({ name = f.name, qualifier = M.qualifier_of(f.annotations), how = 'field', field = f }, f.type)
    end
  end

  for _, m in ipairs(t.methods) do
    if not m.constructor and scanner.find_any(m.annotations, { 'Autowired', 'Inject' }) then
      for _, p in ipairs(m.params) do
        if not M.is_value(p.annotations) then
          add({
            name = p.name,
            qualifier = M.qualifier_of(p.annotations),
            how = 'setter',
            method = m,
          }, p.type)
        end
      end
    end
  end

  return points
end

return M
