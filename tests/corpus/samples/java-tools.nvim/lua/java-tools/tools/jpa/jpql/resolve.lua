---@mod java-tools.tools.jpa.jpql.resolve JPQL name lookup
---
---@brief [[
---Finds entities by name and follows `alias.a.b` paths through relations and embedded
---attributes, using the entity model of the index.
---@brief ]]

local M = {}

---Looks up an entity (or embeddable) by class or JPQL name.
---@param model java-tools.index.Model
---@param name string
---@return java-tools.index.Entity|nil
function M.entity(model, name)
  local simple = name:match('([%w_$]+)$') or name
  return model.entity_names[simple] or model.entities[simple] or model.embeddables[simple]
end

---Resolves `alias.a.b` to the attribute it ends at and the entity that holds it.
---@param model java-tools.index.Model
---@param analysis java-tools.jpql.Analysis
---@param segments string[]
---@return java-tools.index.Entity|nil holder, java-tools.index.Attribute|nil attr, integer|nil bad index of the first
---segment that does not resolve
function M.resolve(model, analysis, segments)
  local first = segments[1]
  local alias = analysis.aliases[first:lower()]
  local ent

  if alias then
    ent = alias.entity and M.entity(model, alias.entity)
  else
    -- An entity name used as a path root, like in `SELECT Job.title` (rare), or a bad alias.
    ent = M.entity(model, first)

    if not ent then
      return nil, nil, 1
    end
  end

  local attr

  for i = 2, #segments do
    if not ent then
      return nil, nil, i
    end

    attr = ent.by_name[segments[i]]

    if not attr then
      return ent, nil, i
    end

    if i < #segments then
      ent = M.entity(model, attr.target)
    end
  end

  return ent, attr, nil
end

return M
