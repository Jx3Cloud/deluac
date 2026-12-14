---@mod java-tools.java.imports.source the head of a Java file
---
---@brief [[
---Finds the package line and the import lines at the top of a file, and where a first
---import goes when there is none.
---@brief ]]

local M = {}

---@class java-tools.java.imports.Head
---@field package? string
---@field package_row? integer
---@field imports { row: integer, imp: java-tools.java.imports.Import }[]
---@field first? integer Row of the first import.
---@field last? integer Row of the last import.
---@field top integer Row a first import goes to when the file has no package line.

---Whether a line is empty.
---@param line string|nil
---@return boolean
function M.blank(line)
  return line ~= nil and line:match('^%s*$') ~= nil
end

---The row after a license comment at the very top and the blank lines below it, or 1.
---@param lines string[]
---@return integer
local function top_row(lines)
  local i = 1

  if lines[1] and (lines[1]:match('^%s*/%*[^*]') or lines[1]:match('^%s*/%*$')) then
    while lines[i] and not lines[i]:find('*/', 1, true) do
      i = i + 1
    end

    i = i + 1

    while M.blank(lines[i]) do
      i = i + 1
    end
  end

  return i
end

---@param lines string[]
---@return java-tools.java.imports.Head
function M.parse(lines)
  local head = { imports = {}, top = top_row(lines) }
  local in_comment = false

  for i, line in ipairs(lines) do
    local code = line

    if in_comment then
      in_comment = not line:find('*/', 1, true)
      code = ''
    elseif line:match('^%s*/%*') and not line:find('*/', 1, true) then
      in_comment = true
      code = ''
    end

    local pkg = code:match('^%s*package%s+([%w_.]+)%s*;')
    local static, name = code:match('^%s*import%s+(static%s+)([%w_.%*]+)%s*;')
    name = name or code:match('^%s*import%s+([%w_.%*]+)%s*;')

    if pkg then
      head.package, head.package_row = pkg, i
    elseif name then
      table.insert(head.imports, { row = i, imp = { name = name, static = static ~= nil } })
      head.first = head.first or i
      head.last = i
    elseif code:match('^%s*[%w@]') then
      -- The first type declaration ends the head.
      break
    end
  end

  return head
end

---The lines between the first and the last import, comments and blank lines included.
---@param head java-tools.java.imports.Head
---@param lines string[]
---@return string[]
function M.section(head, lines)
  return vim.list_slice(lines, head.first, head.last)
end

---The imports of a head as plain records.
---@param head java-tools.java.imports.Head
---@return java-tools.java.imports.Import[]
function M.list(head)
  return vim.tbl_map(function(e)
    return e.imp
  end, head.imports)
end

return M
