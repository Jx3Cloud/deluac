---@mod java-tools.tools.liquibase.actions.from_diff changes from entity diffs
---
---@brief [[
---Turns the Flyway tool's entity diff into Liquibase changes. Foreign keys come last,
---once every table they point at exists, and a NOT NULL column on an existing table is
---added nullable first with a note to fill it.
---@brief ]]

local M = {}

---Finds the expected column the diff talks about.
local function expected_col(expected, tname, cname)
  for _, t in ipairs(expected) do
    if t.name:lower() == tname:lower() then
      if not cname then
        return t
      end

      for _, c in ipairs(t.columns) do
        if c.name:lower() == cname:lower() then
          return c, t
        end
      end
    end
  end
end

---Primary key column of an expected table.
local function pk_of(expected, tname)
  local t = expected_col(expected, tname)

  for _, c in ipairs(t and t.columns or {}) do
    if c.pk then
      return c.name
    end
  end

  return 'id'
end

local function column_out(c)
  local attrs = { { 'name', c.name }, { 'type', c.type } }

  if c.identity then
    attrs[#attrs + 1] = { 'autoIncrement', true }
  end

  local cons = {}

  if c.pk then
    cons[#cons + 1] = { 'primaryKey', true }
  end

  if not c.nullable or c.pk then
    cons[#cons + 1] = { 'nullable', false }
  end

  if c.unique and not c.pk then
    cons[#cons + 1] = { 'unique', true }
  end

  return { attrs = attrs, constraints = cons }
end

local function fk_out(expected, tname, c)
  return {
    type = 'addForeignKeyConstraint',
    attrs = {
      { 'baseTableName', tname },
      { 'baseColumnNames', c.name },
      { 'constraintName', ('fk_%s_%s'):format(tname, c.name) },
      { 'referencedTableName', c.references },
      { 'referencedColumnNames', pk_of(expected, c.references) },
    },
  }
end

---Liquibase changes for Flyway diff changes.
---@param changes java-tools.flyway.Change[]
---@param expected java-tools.flyway.ExpectedTable[]
---@return java-tools.liquibase.Out[]
function M.from_diff(changes, expected)
  local out = {}
  local fks = {}

  for _, ch in ipairs(changes) do
    if ch.kind == 'create_table' then
      local t = expected_col(expected, ch.table)
      local cols = {}

      for _, c in ipairs(t and t.columns or {}) do
        cols[#cols + 1] = column_out(c)

        if c.references then
          fks[#fks + 1] = fk_out(expected, t.name, c)
        end
      end

      out[#out + 1] = { type = 'createTable', attrs = { { 'tableName', ch.table } }, columns = cols }
    elseif ch.kind == 'add_column' then
      local c = expected_col(expected, ch.table, ch.column)

      if c then
        local nullable = vim.deepcopy(c)
        nullable.nullable = true

        out[#out + 1] =
          { type = 'addColumn', attrs = { { 'tableName', ch.table } }, columns = { column_out(nullable) } }

        if not c.nullable then
          out[#out + 1] = {
            type = 'addNotNullConstraint',
            note = ('Fill %s.%s for existing rows first, or set defaultNullValue'):format(ch.table, c.name),
            attrs = { { 'tableName', ch.table }, { 'columnName', c.name }, { 'columnDataType', c.type } },
          }
        end

        if c.references then
          fks[#fks + 1] = fk_out(expected, ch.table, c)
        end
      end
    elseif ch.kind == 'alter_type' then
      local c = expected_col(expected, ch.table, ch.column)
      out[#out + 1] = {
        type = 'modifyDataType',
        attrs = { { 'tableName', ch.table }, { 'columnName', ch.column }, { 'newDataType', c and c.type or 'text' } },
      }
    elseif ch.kind == 'set_not_null' or ch.kind == 'drop_not_null' then
      local c = expected_col(expected, ch.table, ch.column)
      out[#out + 1] = {
        type = ch.kind == 'set_not_null' and 'addNotNullConstraint' or 'dropNotNullConstraint',
        attrs = {
          { 'tableName', ch.table },
          { 'columnName', ch.column },
          { 'columnDataType', c and c.type or 'text' },
        },
      }
    elseif ch.kind == 'add_fk' then
      local c = expected_col(expected, ch.table, ch.column)

      if c then
        fks[#fks + 1] = fk_out(expected, ch.table, c)
      end
    elseif ch.kind == 'drop_column' then
      out[#out + 1] = { type = 'dropColumn', attrs = { { 'tableName', ch.table }, { 'columnName', ch.column } } }
    elseif ch.kind == 'drop_table' then
      out[#out + 1] = { type = 'dropTable', attrs = { { 'tableName', ch.table } } }
    end
  end

  -- Foreign keys last, once every table they point at exists.
  vim.list_extend(out, fks)

  return out
end

return M
