---@mod java-tools.java.imports.layout import order and groups
---
---@brief [[
---Which group an import belongs to, and how a set of imports is written: groups in the
---order of the project, one blank line between them, sorted inside a group. The order is
---the one jdtls organizes imports with, so both agree.
---@brief ]]

local M = {}

---The order jdtls uses without a project style. `#` is the static imports, `''` everything else.
M.DEFAULT_ORDER = { '#', 'java', 'javax', 'jakarta', 'org', 'com', '' }

---@class java-tools.java.imports.Import
---@field name string Qualified name; for a static import the member too, like `a.b.C.member`.
---@field static boolean

---@class java-tools.java.imports.Opts
---@field root? string Project root, whose import order is used when it sets one.
---@field order? string[] Import order, wins over `root`.

---The import order for `opts`.
---@param opts? java-tools.java.imports.Opts
---@return string[]
function M.order(opts)
  opts = opts or {}

  if opts.order then
    return opts.order
  end

  if opts.root then
    local layout = require('java-tools.tools.format.impl').imports_for(opts.root)

    if layout then
      return layout.order
    end
  end

  return M.DEFAULT_ORDER
end

---Reads `static a.b.C.member` or `a.b.C`.
---@param full string
---@return java-tools.java.imports.Import
function M.parse(full)
  local static = full:match('^static%s+(.+)$')

  return { name = static or full, static = static ~= nil }
end

---The import line.
---@param imp java-tools.java.imports.Import
---@return string
function M.line(imp)
  return 'import ' .. (imp.static and 'static ' or '') .. imp.name .. ';'
end

---The index of the group of `imp` in `order`: the longest matching package prefix wins. An
---import that no entry takes goes last, statics ahead of the rest.
---@param order string[]
---@param imp java-tools.java.imports.Import
---@return integer
function M.key(order, imp)
  local best, best_len = nil, -1

  for i, entry in ipairs(order) do
    local is_static = entry:sub(1, 1) == '#'
    local prefix = is_static and entry:sub(2) or entry

    if is_static == imp.static then
      local len = #prefix

      if len > best_len and (prefix == '' or imp.name:sub(1, len + 1) == prefix .. '.') then
        best, best_len = i, len
      end
    end
  end

  return best or (#order + (imp.static and 1 or 2))
end

---Whether `a` sorts before `b` in the same group.
---@param a java-tools.java.imports.Import
---@param b java-tools.java.imports.Import
---@return boolean
function M.before(a, b)
  return a.name < b.name
end

---The lines of `imports`, one group after the other with a blank line between them.
---@param imports java-tools.java.imports.Import[]
---@param order string[]
---@return string[]
function M.lines(imports, order)
  local groups, keys = {}, {}

  for _, imp in ipairs(imports) do
    local key = M.key(order, imp)

    if not groups[key] then
      groups[key] = {}
      table.insert(keys, key)
    end

    table.insert(groups[key], imp)
  end

  table.sort(keys)

  local out = {}

  for _, key in ipairs(keys) do
    table.sort(groups[key], M.before)

    if #out > 0 then
      table.insert(out, '')
    end

    for _, imp in ipairs(groups[key]) do
      table.insert(out, M.line(imp))
    end
  end

  return out
end

return M
