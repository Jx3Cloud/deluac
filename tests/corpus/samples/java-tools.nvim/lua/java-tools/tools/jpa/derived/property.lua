---@mod java-tools.tools.jpa.derived.property resolving entity properties from a name part
---
---@brief [[
---Finds the attributes a capitalised property path like `AddressZipCode` stands for.
---@brief ]]

local M = {}

---Resolves a capitalised property path like `CompanyName` or `Company_Name` on an entity.
---@param model java-tools.index.Model
---@param ent java-tools.index.Entity
---@param part string
---@return java-tools.index.Attribute[]|nil path
function M.resolve(model, ent, part)
  if part == '' or not ent then
    return nil
  end

  local jpql = require('java-tools.tools.jpa.jpql')

  -- Explicit traversal with underscores.
  if part:find('_', 1, true) then
    local head, rest = part:match('^([^_]+)_(.+)$')
    local attr = ent.by_name[head:sub(1, 1):lower() .. head:sub(2)]

    if not attr then
      return nil
    end

    local sub = M.resolve(model, jpql.entity(model, attr.target), rest)
    return sub and { attr, unpack(sub) } or nil
  end

  local whole = ent.by_name[part:sub(1, 1):lower() .. part:sub(2)]

  if whole then
    return { whole }
  end

  -- Split at each capital from the right: AddressZipCode tries AddressZip+Code, then Address+ZipCode.
  for k = #part, 2, -1 do
    if part:sub(k, k):match('%u') then
      local head = part:sub(1, k - 1)
      local attr = ent.by_name[head:sub(1, 1):lower() .. head:sub(2)]

      if attr then
        local target = jpql.entity(model, attr.target)
        local sub = target and M.resolve(model, target, part:sub(k))

        if sub then
          return { attr, unpack(sub) }
        end
      end
    end
  end

  return nil
end

return M
