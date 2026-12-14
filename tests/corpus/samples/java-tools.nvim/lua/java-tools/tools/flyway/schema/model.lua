---@mod java-tools.tools.flyway.schema.model schema model
---
---@brief [[
---The shapes the replay builds: tables, columns, indexes and where each came from.
---@brief ]]

local M = {}

---@class java-tools.sql.Origin
---@field file string
---@field row integer
---@field col integer
---@field action string

---@class java-tools.sql.Column
---@field name string
---@field type string Lowercased, like `varchar(255)` or `bigint`.
---@field nullable boolean
---@field pk boolean
---@field unique boolean
---@field default? string
---@field identity? boolean
---@field references? { table: string, column?: string }
---@field origin java-tools.sql.Origin Where it was created.
---@field history java-tools.sql.Origin[] Every statement that touched it.

---@class java-tools.sql.Table
---@field name string
---@field columns java-tools.sql.Column[]
---@field by_name table<string, java-tools.sql.Column> Lowercase name to column.
---@field pk string[]
---@field indexes { name: string, columns: string[], unique: boolean, origin: java-tools.sql.Origin }[]
---@field origin java-tools.sql.Origin
---@field history java-tools.sql.Origin[]

---@class java-tools.sql.Schema
---@field tables table<string, java-tools.sql.Table> Lowercase name to table.
---@field sequences table<string, java-tools.sql.Origin>
---@field files string[] Sources replayed, in order.
---@field versions { version: string, description: string, path: string, repeatable: boolean }[]
---@field errors { file: string, row: integer, message: string }[]

---Lowercase table name without its schema prefix: public.users becomes users.
---@param name string
---@return string
function M.norm(name)
  return (name:match('([^.]+)$') or name):lower()
end

---@return java-tools.sql.Schema
function M.empty()
  return { tables = {}, sequences = {}, files = {}, versions = {}, errors = {} }
end

---@param schema java-tools.sql.Schema
---@param name string
---@return java-tools.sql.Table|nil
function M.table(schema, name)
  return schema.tables[M.norm(name)]
end

return M
