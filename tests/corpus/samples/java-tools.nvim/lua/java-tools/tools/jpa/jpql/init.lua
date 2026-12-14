---@mod java-tools.tools.jpa.jpql JPQL and HQL analysis
---
---@brief [[
---Reads JPQL/HQL against the project's entities: which aliases stand for which
---entities, whether each path like `u.roles.name` exists, and what can come next at
---a position. Works on partial queries, so completion works while typing.
---
---Offsets are 1-based byte offsets into the query text.
---@brief ]]

local analyze = require('java-tools.tools.jpa.jpql.analyze')
local complete = require('java-tools.tools.jpa.jpql.complete')
local data = require('java-tools.tools.jpa.jpql.data')
local resolve = require('java-tools.tools.jpa.jpql.resolve')

local M = {}

M.KEYWORDS = data.KEYWORDS
M.FUNCTIONS = data.FUNCTIONS
M.entity = resolve.entity
M.resolve = resolve.resolve
M.analyze = analyze.analyze
M.complete = complete.complete

---Where the thing at `offset` is declared: an entity, an attribute or an alias.
---@param model java-tools.index.Model
---@param text string
---@param offset integer
---@return { path: string, row: integer, col: integer }|nil
function M.definition(model, text, offset)
  local a = analyze.analyze(model, text)

  for _, r in ipairs(a.entity_refs) do
    if offset >= r.s and offset <= r.e + 1 then
      local ent = resolve.entity(model, r.name)

      if ent then
        return { path = ent.path, row = ent.type.row, col = ent.type.col }
      end
    end
  end

  for _, p in ipairs(a.paths) do
    for k, seg in ipairs(p.segments) do
      if offset >= seg.s and offset <= seg.e + 1 then
        if k == 1 then
          local al = a.aliases[seg.name:lower()]

          if al then
            return { alias = al }
          end
        end

        local names = {}

        for x = 1, k do
          names[x] = p.segments[x].name
        end

        local _, attr = resolve.resolve(model, a, names)

        if attr then
          return { path = attr.path, row = attr.field.row, col = attr.field.col }
        end
      end
    end
  end

  for _, al in pairs(a.aliases) do
    if offset >= al.s and offset <= al.e + 1 and al.entity then
      local ent = resolve.entity(model, al.entity)

      if ent then
        return { path = ent.path, row = ent.type.row, col = ent.type.col }
      end
    end
  end
end

return M
