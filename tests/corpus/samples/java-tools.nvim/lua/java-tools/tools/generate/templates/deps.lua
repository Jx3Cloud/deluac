---@mod java-tools.tools.generate.templates.deps what a class under test is built from
---
---@brief [[
---The constructor parameters of a class, read from its source, for the Mockito fields of a service test.
---An explicit constructor decides. Without one, Lombok's `@RequiredArgsConstructor` takes the final fields
---that have no value yet and the `@NonNull` ones, and `@AllArgsConstructor` takes every field without a value.
---`@Data` acts like the first and `@Value` like the second, unless a constructor annotation is on the class too.
---A class with only a no-argument constructor, or none, has no dependencies.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.generate.Dep
---@field type string As written in the constructor.
---@field name string
---@field imports string[] What the type and its type arguments need, from the imports of the class.

---The constructor Spring would call: the @Autowired one, else the one with the most parameters.
---@param t java-tools.java.Type
---@return java-tools.java.Method|nil
local function constructor_of(t)
  local best

  for _, m in ipairs(t.methods) do
    if m.constructor and not m.modifiers.private then
      if scanner.find(m.annotations, 'Autowired') then
        return m
      end

      if not best or #m.params > #best.params then
        best = m
      end
    end
  end

  return best
end

---The fields a Lombok constructor annotation takes as parameters, in declaration order.
---@param t java-tools.java.Type
---@return { name: string, type: string }[]
local function lombok_params(t)
  local has = function(name)
    return scanner.find(t.annotations, name) ~= nil
  end
  -- @Data and @Value only make a constructor when no constructor annotation is on the class.
  local own = has('AllArgsConstructor') or has('RequiredArgsConstructor') or has('NoArgsConstructor')
  local all = has('AllArgsConstructor') or (has('Value') and not own)
  local required = has('RequiredArgsConstructor') or (has('Data') and not own)

  if not all and not required then
    return {}
  end

  return vim.tbl_filter(function(f)
    if f.modifiers.static or f.initialized then
      return false
    end

    return all or f.modifiers.final or scanner.find(f.annotations, 'NonNull') ~= nil
  end, t.fields)
end

---Whether `word` is a type of the package `pkg` in a main or test source folder of the project.
---@param root string
---@param pkg string
---@param word string
---@return boolean
local function in_package(root, pkg, word)
  local rel = pkg:gsub('%.', '/') .. '/' .. word .. '.java'

  for _, kind in ipairs { 'main', 'test' } do
    for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, kind)) do
      if vim.uv.fs_stat(vim.fs.joinpath(dir, rel)) then
        return true
      end
    end
  end

  return false
end

---@class java-tools.generate.DepsWhere
---@field pkg string Package the test goes in.
---@field root string Project root.

---The imports of `file` that name a type used in `ty`. A type of the subject's own package needs one too
---when the test goes in another package.
---@param file java-tools.java.File
---@param ty string
---@param where? java-tools.generate.DepsWhere
---@return string[]
local function imports_for(file, ty, where)
  local found = {}

  for word in ty:gmatch('%u[%w_]*') do
    local named = false

    for _, imp in ipairs(file.imports) do
      if imp:match('%.' .. word .. '$') then
        named = true

        if not vim.list_contains(found, imp) then
          table.insert(found, imp)
        end
      end
    end

    if
      not named
      and where
      and file.package
      and where.pkg ~= file.package
      and in_package(where.root, file.package, word)
    then
      table.insert(found, file.package .. '.' .. word)
    end
  end

  return found
end

---Dependencies of the class `subject` in `text`, in constructor order.
---@param text string
---@param subject string Simple class name.
---@param where? java-tools.generate.DepsWhere Where the test goes, for types of the subject's own package.
---@return java-tools.generate.Dep[]
function M.of(text, subject, where)
  local file = scanner.scan(text)

  for _, t in ipairs(file.all_types) do
    if t.name == subject and t.kind == 'class' then
      local ctor = constructor_of(t)

      return vim.tbl_map(function(p)
        return { type = p.type, name = p.name, imports = imports_for(file, p.type, where) }
      end, ctor and ctor.params or lombok_params(t))
    end
  end

  return {}
end

return M
