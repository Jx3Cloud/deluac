---@mod java-tools.tools.mapstruct.dto a data class made from the fields of another type
---
---@brief [[
---Writes the DTO a mapper needs when there is none yet: a record on Java 16 and later,
---optionally with a static `from` factory that reads the source, and a final class with a
---constructor and getters before that.
---@brief ]]

local emit = require('java-tools.tools.mapstruct.emit')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.mapstruct.DtoOpts
---@field name string
---@field package? string
---@field fields java-tools.java.Property[] The properties of the source the DTO takes.
---@field source java-tools.java.TypeEntry
---@field source_var string
---@field java integer Major version of Java the project compiles for.
---@field factory boolean A record gets a static `from(source)`.
---@field indent string One level of indentation.
---@field root? string Project root.

---@param fields java-tools.java.Property[]
---@return string
local function parameters(fields)
  return table.concat(
    vim.tbl_map(function(f)
      return f.type .. ' ' .. f.name
    end, fields),
    ', '
  )
end

---The `from` factory of a record, one argument per component.
---@param o java-tools.mapstruct.DtoOpts
---@return string
local function factory(o)
  local reads = vim.tbl_map(function(f)
    return emit.read(o.source_var, f)
  end, o.fields)

  local lines = {
    '',
    ('%spublic static %s from(%s %s) {'):format(o.indent, o.name, o.source.type.name, o.source_var),
    ('%sreturn new %s(%s);'):format(o.indent:rep(2), o.name, table.concat(reads, ', ')),
    o.indent .. '}',
  }

  return table.concat(lines, '\n') .. '\n'
end

---A final class with private final fields, a constructor and getters.
---@param o java-tools.mapstruct.DtoOpts
---@return string
local function class(o)
  local i = o.indent
  local lines = { ('public final class %s {'):format(o.name), '' }

  for _, f in ipairs(o.fields) do
    lines[#lines + 1] = ('%sprivate final %s %s;'):format(i, f.type, f.name)
  end

  vim.list_extend(lines, { '', ('%spublic %s(%s) {'):format(i, o.name, parameters(o.fields)) })

  for _, f in ipairs(o.fields) do
    lines[#lines + 1] = ('%sthis.%s = %s;'):format(i:rep(2), f.name, f.name)
  end

  lines[#lines + 1] = i .. '}'

  for _, f in ipairs(o.fields) do
    local get = (f.type == 'boolean' and 'is' or 'get') .. util.upper_first(f.name)
    vim.list_extend(lines, {
      '',
      ('%spublic %s %s() {'):format(i, f.type, get),
      ('%sreturn %s;'):format(i:rep(2), f.name),
      i .. '}',
    })
  end

  lines[#lines + 1] = '}'

  return table.concat(lines, '\n') .. '\n'
end

---The source of the DTO file.
---@param o java-tools.mapstruct.DtoOpts
---@return string
function M.render(o)
  local types = vim.tbl_map(function(f)
    return f.type
  end, o.fields)

  local imports = emit.imports_for(o.source.file, types)
  local head = emit.head(o.package, imports, o.root)

  if o.java < 16 then
    return head .. class(o)
  end

  if o.factory then
    return ('%spublic record %s(%s) {\n%s}\n'):format(head, o.name, parameters(o.fields), factory(o))
  end

  return ('%spublic record %s(%s) {}\n'):format(head, o.name, parameters(o.fields))
end

return M
