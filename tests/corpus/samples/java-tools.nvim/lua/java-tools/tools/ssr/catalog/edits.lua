---@mod java-tools.tools.ssr.catalog.edits file edits of the fixes
---
---@brief [[
---Edits a fix applies to the whole file after its replacements, like an annotation above
---a class. Imports are added and dropped by |java-tools.java.imports|.
---@brief ]]

local M = {}

---Adds an annotation above the declaration of class `class_name`, unless it has it.
---@param text string
---@param annotation string like `@RequiredArgsConstructor`
---@param class_name string
---@return string
function M.annotate_class(text, annotation, class_name)
  local name = annotation:match('^@([%w_.]+)')
  local nl = text:find('\n[^\n]-%f[%w_]class%s+' .. class_name .. '%f[^%w_]')
  local line_start

  if nl then
    line_start = nl + 1
  elseif text:find('^[^\n]-%f[%w_]class%s+' .. class_name .. '%f[^%w_]') then
    line_start = 1
  else
    return text
  end

  local decl = text:sub(line_start):match('^([^\n]*)')
  local head = text:sub(1, line_start - 1)

  -- The class's own annotations sit between the previous `;` or `}` and the declaration.
  local block_start = 1

  for pos in head:gmatch('()[;}]') do
    block_start = pos + 1
  end

  if (head:sub(block_start) .. decl):find('@' .. name .. '%f[^%w_]') then
    return text
  end

  local indent = decl:match('^(%s*)') or ''

  return text:sub(1, line_start - 1) .. indent .. annotation .. '\n' .. text:sub(line_start)
end

return M
