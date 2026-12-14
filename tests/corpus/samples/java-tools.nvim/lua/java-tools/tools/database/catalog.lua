---@mod java-tools.tools.database.catalog cached table metadata
---
---@brief [[
---Tables and columns of a connection's default schema, loaded once in the
---background after connecting and kept for completion, so completion answers from
---memory. `refresh` reloads it, and the console refreshes it after DDL.
---@brief ]]

local jdbc = require('java-tools.tools.database.jdbc')

local M = {}

---@class java-tools.db.Table
---@field name string
---@field schema? string
---@field type string TABLE or VIEW
---@field columns { name: string, type: string, nullable: boolean, default?: string }[]

---@class java-tools.db.Catalog
---@field tables table<string, java-tools.db.Table> by lower-case name
---@field loading boolean
---@field catalog? string
---@field schema? string

local cache = {} ---@type table<string, java-tools.db.Catalog>

local MAX_COLUMNS = 20000

---Where tables live for a connection: MySQL keeps them in catalogs, the rest in schemas.
---@param info table connect answer
---@return { catalog?: string, schema?: string }
function M.scope(info)
  local product = (info.product or ''):lower()

  if product:find('mysql') or product:find('mariadb') then
    return { catalog = info.catalog ~= '' and info.catalog or nil }
  end

  return { schema = info.schema ~= '' and info.schema or nil, catalog = info.catalog ~= '' and info.catalog or nil }
end

---@param v any
---@return string|nil
local function str(v)
  if v == nil or v == vim.NIL then
    return nil
  end

  return tostring(v)
end

---Loads tables and columns of the default schema in the background.
---@param root string
---@param src java-tools.db.Source
---@param cb? fun(cat: java-tools.db.Catalog)
function M.load(root, src, cb)
  local info = jdbc.connected(root, src.id)

  if not info then
    return
  end

  local scope = M.scope(info)
  ---@type java-tools.db.Catalog
  local cat = { tables = {}, loading = true, catalog = scope.catalog, schema = scope.schema }
  cache[src.id] = cat

  jdbc.meta(root, src, 'tables', scope, function(res)
    for _, t in ipairs(res.ok and res.tables or {}) do
      local name = str(t.table_name)

      if name then
        cat.tables[name:lower()] =
          { name = name, schema = str(t.table_schem), type = str(t.table_type) or 'TABLE', columns = {} }
      end
    end

    jdbc.meta(root, src, 'columns', scope, function(cres)
      local count = 0

      for _, c in ipairs(cres.ok and cres.columns or {}) do
        local t = cat.tables[(str(c.table_name) or ''):lower()]

        if t and count < MAX_COLUMNS then
          count = count + 1
          table.insert(t.columns, {
            name = str(c.column_name),
            type = (str(c.type_name) or '')
              .. (c.column_size ~= vim.NIL and c.column_size and ('(' .. c.column_size .. ')') or ''),
            nullable = str(c.is_nullable) ~= 'NO',
            default = str(c.column_def),
          })
        end
      end

      cat.loading = false

      if cb then
        cb(cat)
      end
    end)
  end)
end

---@param id string source id
---@return java-tools.db.Catalog|nil
function M.get(id)
  return cache[id]
end

---@param root string
---@param src java-tools.db.Source
function M.refresh(root, src)
  M.load(root, src)
end

return M
