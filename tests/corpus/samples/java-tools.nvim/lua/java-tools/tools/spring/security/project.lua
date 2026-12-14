---@mod java-tools.tools.spring.security.project facts read from every source file
---
---@brief [[
---Some answers need the whole project, like which roles it uses or whether any class
---turns method security on. Each file's part is read once and kept until the file changes,
---and the total is kept until the index changes.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.security.Fold
---@field init fun(): any The total before any file is merged.
---@field read fun(text: string, path: string): any|nil What one file contributes, nil for nothing.
---@field merge fun(total: any, found: any, path: string) Adds what a file contributed to the total.
---@field finish? fun(total: any): any

---@type table<string, { revision: integer, value: any, found: table<string, { stamp: any, found: any }> }>
local cache = {}

---Folds what each indexed file contributes into a total, once per index revision. The revision
---counts edits inside method bodies too, where a fact like a role may sit. A file is read again
---only when its stamp changed, so an edit costs one file and not the whole project.
---@param root string
---@param key string Names the fact, so different folds don't share a cache entry.
---@param fold java-tools.security.Fold
---@return any
function M.fold(root, key, fold)
  local idx = require('java-tools.java.index').get(root)
  local id = root .. '\0' .. key
  local hit = cache[id]

  if hit and hit.revision == idx.revision then
    return hit.value
  end

  local before = hit and hit.found or {}
  local found = {}
  local total = fold.init()

  for path, entry in pairs(idx.files or {}) do
    local known = before[path]

    if not known or known.stamp ~= entry.stamp then
      known = { stamp = entry.stamp, found = fold.read(util.file_text(path) or '', path) or false }
    end

    found[path] = known

    if known.found then
      fold.merge(total, known.found, path)
    end
  end

  if fold.finish then
    total = fold.finish(total)
  end

  cache[id] = { revision = idx.revision, value = total, found = found }

  return total
end

return M
