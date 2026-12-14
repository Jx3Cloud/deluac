---@mod java-tools.tools.generate.templates new-file templates
---
---@brief [[
---Pure functions that turn a kind and a name into Java source. No editor state here,
---so the specs can check every template.
---@brief ]]

local kinds = require('java-tools.tools.generate.templates.kinds')
local name = require('java-tools.tools.generate.templates.name')

local M = {
  parse_name = name.parse_name,
  package_of_path = name.package_of_path,
  path_for = name.path_for,
  constructor_deps = require('java-tools.tools.generate.templates.deps').of,
}

---@type table<string, fun(o: java-tools.generate.Opts): string[]>
M.kinds = vim.tbl_extend('error', kinds, { test = require('java-tools.tools.generate.templates.test') })

---Source lines for a new file.
---@param kind string
---@param o java-tools.generate.Opts
---@return string[]
function M.render(kind, o)
  local fn = M.kinds[kind]
  assert(fn, 'unknown kind ' .. tostring(kind))
  return fn(o)
end

---Kinds in menu order.
M.ORDER = {
  'class',
  'interface',
  'enum',
  'record',
  'annotation',
  'exception',
  'controller',
  'rest-controller',
  'service',
  'repository',
  'entity',
  'configuration',
  'test',
}

---Which test template fits a class, from its source.
---@param text string
---@return 'controller'|'repository'|'service'|'plain'
function M.subject_kind(text)
  if text:find('@RestController', 1, true) or text:find('@Controller', 1, true) then
    return 'controller'
  elseif text:find('@Repository', 1, true) or text:match('extends%s+%w*Repository%s*<') then
    return 'repository'
  elseif text:find('@Service', 1, true) or text:find('@Component', 1, true) then
    return 'service'
  end

  return 'plain'
end

return M
