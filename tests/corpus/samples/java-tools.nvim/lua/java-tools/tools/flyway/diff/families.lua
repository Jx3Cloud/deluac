---@mod java-tools.tools.flyway.diff.families SQL type comparison
---
---@brief [[
---Compares column types loosely, so `varchar(255)` matches `character varying(255)` and
---types Hibernate reads and writes the same way count as equal.
---@brief ]]

local M = {}

---Loosely normalised type, so `varchar(255)` matches `character varying(255)` and `int` matches `integer`.
---@param t string
---@return string
function M.norm_type(t)
  t = t:lower():gsub('%s+', ' ')
  t = t:gsub('character varying', 'varchar'):gsub('^int4$', 'integer'):gsub('^int$', 'integer')
  t = t:gsub('^int8', 'bigint'):gsub('^int2', 'smallint'):gsub('^bool$', 'boolean'):gsub('^decimal', 'numeric')
  t = t:gsub('timestamp%(6%)', 'timestamp'):gsub('time%(6%)', 'time'):gsub('timestamptz', 'timestamp with time zone')
  t = t:gsub('^serial$', 'integer'):gsub('^bigserial$', 'bigint'):gsub('%s*,%s*', ',')
  t = t:gsub('datetime%(6%)', 'datetime')
  return t
end

local FAMILIES = {
  { 'timestamp', 'datetime', 'timestamptz' },
  { 'text', 'longtext', 'mediumtext', 'tinytext', 'clob', 'varchar(max)', 'nvarchar(max)', 'character large object' },
  { 'boolean', 'bit', 'tinyint(1)', 'bool', 'number(1' },
  { 'blob', 'mediumblob', 'longblob', 'tinyblob', 'varbinary', 'bytea', 'binary large object', 'oid' },
  { 'integer', 'int', 'mediumint', 'number(10' },
  { 'bigint', 'number(19' },
  { 'smallint', 'tinyint' },
  { 'numeric', 'decimal', 'number' },
  { 'double', 'float', 'real', 'double precision' },
  { 'varchar', 'nvarchar', 'varchar2', 'character varying', 'char varying', 'char' },
  { 'json', 'jsonb' },
  { 'uuid', 'binary(16)', 'uniqueidentifier', 'raw(16)' },
}

---The family of a type: equal for types Hibernate reads and writes the same way.
---@param t string
---@return string
function M.family(t)
  t = M.norm_type(t)

  for i, fam in ipairs(FAMILIES) do
    for _, prefix in ipairs(fam) do
      if
        t == prefix
        or vim.startswith(t, prefix .. '(')
        or vim.startswith(t, prefix .. ' ')
        or (prefix:sub(-1) == '(' and vim.startswith(t, prefix))
      then
        return 'f' .. i
      end
    end
  end

  return t:match('^[%a ]+') or t
end

return M
