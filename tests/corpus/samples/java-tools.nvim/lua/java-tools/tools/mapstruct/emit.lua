---@mod java-tools.tools.mapstruct.emit pieces every generated file shares
---
---@brief [[
---The head of a file, imports a file needs for the types it writes, and the
---expression that reads a property off a variable.
---@brief ]]

local M = {}

---The expression that reads `prop` off `var`: its getter, a record's accessor, or the
---public field.
---@param var string
---@param prop java-tools.java.Property
---@return string
function M.read(var, prop)
  return prop.call and ('%s.%s()'):format(var, prop.call) or ('%s.%s'):format(var, prop.name)
end

---Imports of `file` that the written types use, so a copied field type keeps compiling.
---@param file java-tools.java.File
---@param types string[]
---@return string[]
function M.imports_for(file, types)
  local words = {}

  for _, ty in ipairs(types) do
    for word in ty:gmatch('[%w_$]+') do
      words[word] = true
    end
  end

  local out = {}

  for _, imp in ipairs(file.imports) do
    if words[imp:match('([%w_$]+)$')] then
      out[#out + 1] = imp
    end
  end

  return out
end

---The text from the package line to the blank line before the type.
---@param package string|nil
---@param imports string[]
---@param root? string Project root, whose import order the imports follow.
---@return string
function M.head(package, imports, root)
  local lines = require('java-tools.java.imports').header(package, imports, { root = root })

  return #lines > 0 and table.concat(lines, '\n') .. '\n' or ''
end

return M
