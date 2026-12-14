---@mod java-tools.tools.designer.source.layout Java member layout
---
---@brief [[
---Finds where things sit in a class: the body indentation, the row a field ends on,
---where a member starts, and writes the getter and setter lines of a field.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---Indentation of the class body: the first field's, or four spaces.
---@param lines string[]
---@param t java-tools.java.Type
---@return string
function M.body_indent(lines, t)
  local f = t.fields[1]

  if f then
    return (lines[f.row + 1] or ''):match('^(%s*)') or '    '
  end

  return '    '
end

---Row (1-based line) of the `;` that ends a field declaration.
function M.field_end_row(text, starts, f)
  local depth = 0

  for p = f.s, #text do
    local c = text:sub(p, p)

    if c == '{' or c == '(' then
      depth = depth + 1
    elseif c == '}' or c == ')' then
      depth = depth - 1
    elseif c == ';' and depth <= 0 then
      return (scanner.rc(starts, p)) + 1
    end
  end

  return f.row + 1
end

---First row (1-based) of a field or method with its annotations and Javadoc.
function M.decl_start_row(lines, member)
  local row = member.row + 1

  for _, a in ipairs(member.annotations or {}) do
    row = math.min(row, a.row + 1)
  end

  -- Javadoc or comments right above belong to the member.
  while
    row > 1 and (lines[row - 1]:match('^%s*%*') or lines[row - 1]:match('^%s*/%*%*') or lines[row - 1]:match('^%s*//'))
  do
    row = row - 1
  end

  return row
end

---Getter and setter lines for a field.
function M.accessors(indent, spec, getters, setters)
  local out = {}
  local cap = spec.name:sub(1, 1):upper() .. spec.name:sub(2)
  local is_bool = spec.type == 'boolean'

  if getters then
    vim.list_extend(out, {
      '',
      ('%spublic %s %s%s() {'):format(indent, spec.type, is_bool and 'is' or 'get', cap),
      ('%s    return %s;'):format(indent, spec.name),
      indent .. '}',
    })
  end

  if setters then
    vim.list_extend(out, {
      '',
      ('%spublic void set%s(%s %s) {'):format(indent, cap, spec.type, spec.name),
      ('%s    this.%s = %s;'):format(indent, spec.name, spec.name),
      indent .. '}',
    })
  end

  return out
end

return M
