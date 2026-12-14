---@mod java-tools.tools.generate.templates.lines building blocks of a source file
---
---@brief [[
---Writes the package line, the imports and the braces of a type, the parts every template
---share.
---@brief ]]

local M = {}

---@class java-tools.generate.Opts
---@field pkg string Package, empty for the default package.
---@field cls string Simple class name.
---@field root? string Project root, whose import order the imports follow.
---@field lombok? boolean The project uses Lombok.
---@field persistence? string `jakarta` or `javax`.
---@field subject? string Simple name of the class a test or repository is about.
---@field subject_kind? 'controller'|'repository'|'service'|'plain' Shapes the test template.
---@field junit4? boolean The project writes JUnit 4 tests. Only the Mockito service test follows it.
---@field deps? java-tools.generate.Dep[] Constructor parameters of the subject, which become Mockito fields.
---@field id_type? string Id type of a repository's entity. Default Long.
---@field boot_major? integer Spring Boot major version. Test slice packages moved in Boot 4, so an unknown version
---keeps the older ones that Boot 2 and 3 share.

---The package line and the imports of a new file, with a blank line after each.
---@param o java-tools.generate.Opts
---@param imports? string[]
---@return string[]
function M.header(o, imports)
  return require('java-tools.java.imports').header(o.pkg, imports or {}, { root = o.root })
end

---Appends the type declaration `decl` with its members indented by four spaces, the braces on the
---declaration's line and on their own. An empty type is `{` and `}` on two lines.
---@param lines string[]
---@param decl string
---@param inner? string[]
---@return string[]
function M.body(lines, decl, inner)
  table.insert(lines, decl .. ' {')

  for _, l in ipairs(inner or {}) do
    table.insert(lines, l == '' and '' or ('    ' .. l))
  end

  table.insert(lines, '}')

  return lines
end

---`name` without the first of `suffixes` it ends with, when something is left.
---@param name string
---@param suffixes string[]
---@return string
function M.strip(name, suffixes)
  for _, s in ipairs(suffixes) do
    if #name > #s and name:sub(-#s) == s then
      return name:sub(1, -#s - 1)
    end
  end

  return name
end

return M
