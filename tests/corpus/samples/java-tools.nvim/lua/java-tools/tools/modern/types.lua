---@mod java-tools.tools.modern.types the declared types the rules need to know about
---
---@brief [[
---Finds the declaration of a type by its simple name, in the file first and then in the
---project index when it has been built, and answers the questions that a rewrite of a
---type hierarchy depends on.
---@brief ]]

local M = {}

-- Classes of the JDK that nothing can extend.
local FINAL_JDK = {
  String = true,
  Integer = true,
  Long = true,
  Double = true,
  Float = true,
  Short = true,
  Byte = true,
  Character = true,
  Boolean = true,
}

---The project model, when the index of the project has been built.
---@param f java-tools.concurrency.File
---@return java-tools.index.Model|nil
function M.model(f)
  local index = require('java-tools.java.index')

  return index.is_built(f.root) and index.model(f.root) or nil
end

---The declaration of the type called `name`, when exactly one is known.
---@param f java-tools.concurrency.File
---@param name string
---@return java-tools.java.Type|nil
function M.find(f, name)
  for _, ty in ipairs(f:parsed().all_types) do
    if ty.name == name then
      return ty
    end
  end

  local model = M.model(f)
  local list = model and model.types[name]

  return list and #list == 1 and list[1].type or nil
end

---Whether nothing can extend or implement the type `name`: a final JDK class, a record,
---an enum or a final class.
---@param f java-tools.concurrency.File
---@param name string
---@return boolean
function M.leaf(f, name)
  if FINAL_JDK[name] then
    return true
  end

  local ty = M.find(f, name)

  return ty ~= nil and (ty.kind == 'record' or ty.kind == 'enum' or ty.modifiers.final == true)
end

---`text` without white space, to compare type names written in different styles.
---@param text string
---@return string
function M.squash(text)
  return (text:gsub('%s', ''))
end

return M
