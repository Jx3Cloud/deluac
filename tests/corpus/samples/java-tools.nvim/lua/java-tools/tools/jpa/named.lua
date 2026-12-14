---@mod java-tools.tools.jpa.named named queries
---
---@brief [[
---The @NamedQuery and @NamedNativeQuery declarations of a project, by name. They back
---createNamedQuery("Book.byTitle") and Spring Data repository methods named after them:
---`findByTitle` on a repository of `Book` runs `Book.findByTitle` when it exists.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.jpa.NamedQuery
---@field name string
---@field query string
---@field native boolean
---@field entity string Class it is declared on.
---@field path string
---@field row integer
---@field col integer

local cache = setmetatable({}, { __mode = 'k' }) ---@type table<table, table<string, java-tools.jpa.NamedQuery>>

---@param out table<string, java-tools.jpa.NamedQuery>
---@param ann java-tools.java.Annotation
---@param ent java-tools.index.Entity
local function add(out, ann, ent)
  local name = scanner.arg_string(ann, 'name')

  if name then
    out[name] = {
      name = name,
      query = scanner.arg_string(ann, 'query') or '',
      native = ann.name == 'NamedNativeQuery',
      entity = ent.class,
      path = ent.path,
      row = ann.row,
      col = ann.col,
    }
  end
end

---Every named query of a model, by name. Cached per model.
---@param model java-tools.index.Model
---@return table<string, java-tools.jpa.NamedQuery>
function M.all(model)
  if cache[model] then
    return cache[model]
  end

  local out = {}

  for _, ent in pairs(model.entities) do
    for _, ann in ipairs(ent.type.annotations) do
      if ann.name == 'NamedQuery' or ann.name == 'NamedNativeQuery' then
        add(out, ann, ent)
      elseif ann.name == 'NamedQueries' or ann.name == 'NamedNativeQueries' then
        local v = ann.args.value

        for _, item in ipairs(v and v.kind == 'array' and v.value or { v }) do
          if item and item.kind == 'annotation' then
            add(out, item.value, ent)
          end
        end
      end
    end
  end

  cache[model] = out

  return out
end

---The named query a Spring Data repository method runs by convention, if any.
---@param model java-tools.index.Model
---@param entity java-tools.index.Entity
---@param method string
---@return java-tools.jpa.NamedQuery|nil
function M.for_method(model, entity, method)
  local all = M.all(model)
  return all[(entity.name or entity.class) .. '.' .. method] or all[entity.class .. '.' .. method]
end

return M
