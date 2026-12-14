---@mod java-tools.java.index.place Where a derived record sits
---
---@brief [[
---Beans and injection points show where their declaration is. They look the position up
---in the scanned declaration they came from, instead of copying it. When the user types
---inside a method body the scan is moved in place (see `java-tools.java.index.shape`),
---and every record that points into it reads the new position without being rebuilt.
---@brief ]]

local M = {}

local AT = {
  __index = function(rec, key)
    if key == 'row' or key == 'col' then
      local at = rawget(rec, 'at')

      return at and at[key]
    end
  end,
}

---Makes `rec.row` and `rec.col` follow `at`, a scanned type, field or method.
---@generic T: table
---@param rec T
---@param at { row: integer, col: integer }
---@return T
function M.at(rec, at)
  rec.at = at

  return setmetatable(rec, AT)
end

return M
