---@mod java-tools.tools.generate.templates.name names and paths of new files
---
---@brief [[
---Splits what the user typed into a package and a class name, reads the package from a
---file path, and builds the path of a class in a source root.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Splits user input into a package and class name.
---
---`Foo` goes to the current package, `.web.Foo` is relative to it, and
---`com.acme.Foo` is fully qualified.
---@param input string
---@param current string current package, may be empty
---@return string|nil pkg, string|nil cls
function M.parse_name(input, current)
  input = vim.trim(input or ''):gsub('%.java$', '')

  if input == '' then
    return nil, nil
  end

  local pkg

  if input:sub(1, 1) == '.' then
    local rel = input:sub(2)
    local p, c = rel:match('^(.*)%.([^.]+)$')

    if p then
      pkg = current ~= '' and (current .. '.' .. p) or p
      input = c
    else
      pkg = current
      input = rel
    end
  else
    local p, c = input:match('^(.*)%.([^.]+)$')

    if p then
      pkg = p
      input = c
    else
      pkg = current
    end
  end

  if not input:match('^[%a_$][%w_$]*$') then
    return nil, nil
  end

  if pkg ~= '' and not pkg:match('^[%a_][%w_]*[%w_.]*$') then
    return nil, nil
  end

  -- Class names start with a capital, so `book` makes `Book`.
  return pkg, util.upper_first(input)
end

---Package of a Java source file from its path, using the src/<set>/java convention.
---@param path string
---@return string|nil pkg, string|nil source_root
function M.package_of_path(path)
  path = path:gsub('\\', '/')
  local root, rest = path:match('^(.*/src/[^/]+/java)/(.*)$')

  if not root then
    return nil, nil
  end

  local dir = rest:match('^(.*)/[^/]+$') or ''

  return dir:gsub('/', '.'), root
end

---File path for a class in a source root.
---@param source_root string
---@param pkg string
---@param cls string
---@return string
function M.path_for(source_root, pkg, cls)
  local dir = pkg == '' and source_root or (source_root .. '/' .. pkg:gsub('%.', '/'))
  return dir .. '/' .. cls .. '.java'
end

return M
