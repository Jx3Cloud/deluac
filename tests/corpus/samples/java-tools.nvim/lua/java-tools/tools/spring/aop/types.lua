---@mod java-tools.tools.spring.aop.types types resolved from source
---
---@brief [[
---Qualified names for the type names a file writes, and the supertypes of a class.
---A name that can't be resolved gives nil and never a guess, so a library type is
---"unknown" for the matcher and not "wrong".
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

local PRIMITIVES = {
  void = true,
  boolean = true,
  byte = true,
  char = true,
  short = true,
  int = true,
  long = true,
  float = true,
  double = true,
}

M.PRIMITIVES = PRIMITIVES

local JAVA_LANG = {}

for name in
  ([[Object String Integer Long Double Float Short Byte Boolean Character Number Void Class Enum Record
  Throwable Exception Error RuntimeException IllegalArgumentException IllegalStateException
  NullPointerException UnsupportedOperationException InterruptedException Runnable Iterable Comparable
  CharSequence AutoCloseable Cloneable StringBuilder Thread Override Deprecated FunctionalInterface
  SuppressWarnings SafeVarargs]]):gmatch('%S+')
do
  JAVA_LANG[name] = true
end

---@class java-tools.aop.Entry
---@field type java-tools.java.Type
---@field file java-tools.java.File
---@field path string

---The class `qualified` names, when the project declares it.
---@param model java-tools.index.Model
---@param qualified string
---@return java-tools.aop.Entry|nil
function M.entry(model, qualified)
  for _, entry in ipairs(model.types[qualified:match('([^.]+)$')] or {}) do
    if entry.type.qualified == qualified then
      return entry
    end
  end
end

local qualified = setmetatable({}, { __mode = 'k' }) ---@type table<table, table<table, table<string, string|false>>>

---@param model java-tools.index.Model
---@param file java-tools.java.File
---@param name string
---@return string|nil
local function resolve(model, file, name)
  local raw = scanner.type_args(name):gsub('%[%]', '')

  if PRIMITIVES[raw] then
    return raw
  end

  local head, rest = raw:match('^([^.]+)(.*)$')

  if not head then
    return nil
  end

  if rest ~= '' and head:match('^%l') then
    return raw
  end

  for _, imp in ipairs(file.imports) do
    if imp:match('([^.]+)$') == head then
      return imp .. rest
    end
  end

  for _, t in ipairs(file.all_types) do
    if t.name == head then
      return t.qualified .. rest
    end
  end

  local package = file.package and (file.package .. '.') or ''

  if M.entry(model, package .. head) then
    return package .. head .. rest
  end

  for _, imp in ipairs(file.imports) do
    local base = imp:match('^(.*)%.%*$')

    if base and M.entry(model, base .. '.' .. head) then
      return base .. '.' .. head .. rest
    end
  end

  if JAVA_LANG[head] then
    return 'java.lang.' .. head .. rest
  end

  return nil
end

---The qualified name of a type name written in `file`, or nil when it can't be told.
---Kept per model.
---@param model java-tools.index.Model
---@param file java-tools.java.File
---@param name string Raw or generic, like `List<Job>`.
---@return string|nil
function M.qualify(model, file, name)
  local by_file = qualified[model]

  if not by_file then
    by_file = setmetatable({}, { __mode = 'k' })
    qualified[model] = by_file
  end

  by_file[file] = by_file[file] or {}

  local hit = by_file[file][name]

  if hit == nil then
    hit = resolve(model, file, name) or false
    by_file[file][name] = hit
  end

  return hit or nil
end

---@class java-tools.aop.Ancestor
---@field q? string Qualified name, when it could be told.
---@field simple string
---@field entry? java-tools.aop.Entry The class in the project.

---@class java-tools.aop.Ancestors
---@field list java-tools.aop.Ancestor[] The class itself first, then every supertype.
---@field open boolean Some supertype isn't in the project, so more may exist above it.

local cache = setmetatable({}, { __mode = 'k' }) ---@type table<table, table<table, java-tools.aop.Ancestors>>

---The class and every supertype of it, transitively.
---@param model java-tools.index.Model
---@param entry java-tools.aop.Entry
---@return java-tools.aop.Ancestors
function M.ancestors(model, entry)
  cache[model] = cache[model] or {}

  local hit = cache[model][entry.type]

  if hit then
    return hit
  end

  local out = { list = {}, open = false }
  cache[model][entry.type] = out

  local seen = {}
  local queue = { entry }

  while #queue > 0 do
    local cur = table.remove(queue, 1)

    if not seen[cur.type] then
      seen[cur.type] = true
      out.list[#out.list + 1] = { q = cur.type.qualified, simple = cur.type.name, entry = cur }

      local parents = vim.list_extend(vim.list_slice(cur.type.extends), cur.type.implements)

      for _, parent in ipairs(parents) do
        local q = M.qualify(model, cur.file, parent)
        local found = q and M.entry(model, q)

        if found then
          table.insert(queue, found)
        else
          out.open = true
          out.list[#out.list + 1] = { q = q, simple = scanner.simple(parent) }
        end
      end
    end
  end

  return out
end

return M
