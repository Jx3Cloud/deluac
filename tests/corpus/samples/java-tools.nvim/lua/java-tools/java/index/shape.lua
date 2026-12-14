---@mod java-tools.java.index.shape What a scanned file declares, apart from where
---
---@brief [[
---Typing inside a method body moves every later position but declares nothing new. These
---helpers tell the two apart: `same` compares two scans of a file while ignoring
---positions, and `move` copies the positions of the newer scan onto the older one. The
---older scan keeps its identity, so everything that points into it stays valid.
---
---Method bodies are not kept by the scanner, except for what tools read from them:
---`returns` and `model` of a method. Those take part in the comparison like any other
---field, so a changed view name still counts as a change.
---@brief ]]

local M = {}

-- Keys that hold a position. `all_types` repeats the types already found through
-- `types`, and `strings` are the raw tokens behind a value that is compared by `value`.
local POSITIONS = { s = true, e = true, row = true, col = true, body_s = true, body_e = true }
local SKIPPED = vim.tbl_extend('error', POSITIONS, { all_types = true, strings = true })

---Whether two scans declare the same thing, wherever it sits in the file.
---@param a table
---@param b table
---@return boolean
function M.same(a, b)
  for key, value in pairs(a) do
    if not SKIPPED[key] then
      local other = b[key]

      if type(value) == 'table' then
        if type(other) ~= 'table' or not M.same(value, other) then
          return false
        end
      elseif value ~= other then
        return false
      end
    end
  end

  for key in pairs(b) do
    if not SKIPPED[key] and a[key] == nil then
      return false
    end
  end

  return true
end

---Copies the positions of `new` onto `old`. Only meant for two scans that are `same`.
---@param old table
---@param new table
function M.move(old, new)
  for key, value in pairs(new) do
    if POSITIONS[key] or key == 'strings' then
      old[key] = value
    elseif key ~= 'all_types' and type(value) == 'table' and type(old[key]) == 'table' then
      M.move(old[key], value)
    end
  end
end

return M
