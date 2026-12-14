---@mod java-tools.tools.mapstruct.interface a MapStruct mapper interface
---
---@brief [[
---Writes a `@Mapper` interface between two types: `toDto` and its list variant, and
---optionally `toEntity`, its list variant and an update method with `@MappingTarget`.
---A `@Mapping` line only appears where the names differ: the source a close name points
---to, or `ignore = true` for a target nothing in the source can fill.
---@brief ]]

local emit = require('java-tools.tools.mapstruct.emit')
local plan = require('java-tools.tools.mapstruct.plan')

local M = {}

---`@Mapping` lines for the target properties whose names do not line up.
---@param d java-tools.mapstruct.Direction
---@param indent string
---@return string[]
local function mappings(d, indent)
  local by_target = {}

  for _, a in ipairs(d.assigned) do
    by_target[a.target.name] = a
  end

  local out = {}

  for _, t in ipairs(d.targets) do
    local a = by_target[t.name]

    if a and a.renamed then
      out[#out + 1] = ('%s@Mapping(target = "%s", source = "%s")'):format(indent, t.name, a.source.name)
    elseif not a then
      out[#out + 1] = ('%s@Mapping(target = "%s", ignore = true)'):format(indent, t.name)
    end
  end

  return out
end

---@param o java-tools.mapstruct.Opts
---@return string
function M.render(o)
  local i = o.indent
  local source, target = o.source.type.name, o.target.type.name
  local n = plan.names(o.source.type, o.target.type)
  local forward = plan.direction(o.model, o.source, o.target, 'mapstruct')
  local back = (o.back or o.update) and plan.direction(o.model, o.target, o.source, 'mapstruct')
  local methods = {}
  local imports = { 'org.mapstruct.Mapper' }

  ---Adds a method, with the `@Mapping` lines of a direction above its signature. A list
  ---method has none: it maps its elements through the method for one.
  ---@param d java-tools.mapstruct.Direction|nil
  ---@param signature string
  local function add(d, signature)
    local lines = d and mappings(d, i) or {}

    if #lines > 0 then
      table.insert(imports, 'org.mapstruct.Mapping')
    end

    lines[#lines + 1] = i .. signature
    methods[#methods + 1] = table.concat(lines, '\n')
  end

  add(forward, ('%s %s(%s %s);'):format(target, n.forward, source, n.source_var))

  if o.lists then
    table.insert(imports, 'java.util.List')
    add(nil, ('List<%s> %s(List<%s> %s);'):format(target, plan.plural(n.forward), source, plan.plural(n.source_var)))
  end

  if back and #back.targets > 0 then
    if o.back then
      add(back, ('%s %s(%s %s);'):format(source, n.back, target, n.target_var))

      if o.lists then
        add(nil, ('List<%s> %s(List<%s> %s);'):format(source, plan.plural(n.back), target, plan.plural(n.target_var)))
      end
    end

    if o.update then
      table.insert(imports, 'org.mapstruct.MappingTarget')
      add(back, ('void %s(%s %s, @MappingTarget %s %s);'):format(n.update, target, n.target_var, source, n.source_var))
    end
  end

  table.insert(imports, o.source.type.qualified)
  table.insert(imports, o.target.type.qualified)

  local annotation = o.spring and '@Mapper(componentModel = "spring")' or '@Mapper'

  return ('%s%s\npublic interface %s {\n\n%s\n}\n'):format(
    emit.head(o.package, imports, o.root),
    annotation,
    o.name,
    table.concat(methods, '\n\n')
  )
end

return M
