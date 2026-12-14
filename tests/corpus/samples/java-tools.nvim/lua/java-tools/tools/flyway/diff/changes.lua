---@mod java-tools.tools.flyway.diff.changes Schema changes
---
---@brief [[
---Compares the expected tables with the schema the migrations build, and renders the
---SQL of a migration from the differences.
---@brief ]]

local ddl = require('java-tools.tools.flyway.diff.ddl')
local expected_tables = require('java-tools.tools.flyway.diff.expected').expected
local families = require('java-tools.tools.flyway.diff.families')

local M = {}

---@class java-tools.flyway.Change
---@field kind 'create_table'|'add_column'|'drop_column'|'alter_type'|'set_not_null'|'drop_not_null'|'add_fk'
---| 'drop_table'
---@field table string
---@field column? string
---@field sql string[]
---@field destructive boolean

---What the migrations miss compared with the entities.
---@param model java-tools.index.Model
---@param schema java-tools.sql.Schema
---@param dialect string
---@return java-tools.flyway.Change[]
function M.diff(model, schema, dialect)
  local changes = {}
  local expected = expected_tables(model, dialect)

  for _, tbl in ipairs(expected) do
    local have = schema.tables[tbl.name:lower()]

    if not have then
      changes[#changes + 1] = {
        kind = 'create_table',
        table = tbl.name,
        sql = ddl.create_table(tbl, dialect),
        destructive = false,
      }
    else
      local mysql = dialect == 'mysql' or dialect == 'mariadb'

      for _, c in ipairs(tbl.columns) do
        local hc = have.by_name[c.name:lower()]

        if not hc then
          local col = vim.deepcopy(c)
          local sql = {}

          -- A NOT NULL column on a table with rows needs a default or a backfill.
          if not c.nullable then
            col.nullable = true
            sql[#sql + 1] = ('ALTER TABLE %s ADD COLUMN %s;'):format(tbl.name, ddl.column_sql(col, dialect))
            sql[#sql + 1] = ('-- update %s set %s = ... where %s is null;'):format(tbl.name, c.name, c.name)
            sql[#sql + 1] = mysql and ('ALTER TABLE %s MODIFY COLUMN %s;'):format(tbl.name, ddl.column_sql(c, dialect))
              or ('ALTER TABLE %s ALTER COLUMN %s SET NOT NULL;'):format(tbl.name, c.name)
          else
            sql[#sql + 1] = ('ALTER TABLE %s ADD COLUMN %s;'):format(tbl.name, ddl.column_sql(col, dialect))
          end

          if c.references then
            sql[#sql + 1] = ('ALTER TABLE %s ADD CONSTRAINT fk_%s_%s FOREIGN KEY (%s) REFERENCES %s;'):format(
              tbl.name,
              tbl.name,
              c.name,
              c.name,
              c.references
            )
          end

          changes[#changes + 1] =
            { kind = 'add_column', table = tbl.name, column = c.name, sql = sql, destructive = false }
        else
          local a, b = families.norm_type(hc.type), families.norm_type(c.type)
          local len_a, len_b = a:match('^varchar%((%d+)'), b:match('^varchar%((%d+)')
          local explicit_len = c.attr and c.attr.length ~= nil
          local mismatch = families.family(a) ~= families.family(b) and not (hc.identity and c.identity)

          -- A length only counts when the entity says it.
          if not mismatch and len_a and len_b and len_a ~= len_b and explicit_len then
            mismatch = true
          end

          if mismatch then
            changes[#changes + 1] = {
              kind = 'alter_type',
              table = tbl.name,
              column = c.name,
              sql = {
                mysql and ('ALTER TABLE %s MODIFY COLUMN %s; -- was %s'):format(
                  tbl.name,
                  ddl.column_sql(c, dialect),
                  hc.type
                ) or ('ALTER TABLE %s ALTER COLUMN %s TYPE %s; -- was %s'):format(
                  tbl.name,
                  c.name,
                  c.type:upper(),
                  hc.type
                ),
              },
              destructive = false,
            }
          end

          if not c.pk and c.nullable ~= hc.nullable and not mysql then
            changes[#changes + 1] = {
              kind = c.nullable and 'drop_not_null' or 'set_not_null',
              table = tbl.name,
              column = c.name,
              sql = {
                ('ALTER TABLE %s ALTER COLUMN %s %s NOT NULL;'):format(
                  tbl.name,
                  c.name,
                  c.nullable and 'DROP' or 'SET'
                ),
              },
              destructive = false,
            }
          end

          if c.references and not hc.references then
            changes[#changes + 1] = {
              kind = 'add_fk',
              table = tbl.name,
              column = c.name,
              sql = {
                ('ALTER TABLE %s ADD CONSTRAINT fk_%s_%s FOREIGN KEY (%s) REFERENCES %s;'):format(
                  tbl.name,
                  tbl.name,
                  c.name,
                  c.name,
                  c.references
                ),
              },
              destructive = false,
            }
          end
        end
      end

      -- Columns no attribute maps to.
      local mapped = {}

      for _, c in ipairs(tbl.columns) do
        mapped[c.name:lower()] = true
      end

      for _, hc in ipairs(have.columns) do
        if not mapped[hc.name:lower()] and tbl.entity then
          changes[#changes + 1] = {
            kind = 'drop_column',
            table = tbl.name,
            column = hc.name,
            sql = { ('-- ALTER TABLE %s DROP COLUMN %s;'):format(tbl.name, hc.name) },
            destructive = true,
          }
        end
      end
    end
  end

  return changes
end

---The SQL of a migration for the given changes.
---@param changes java-tools.flyway.Change[]
---@return string[]
function M.render(changes)
  local lines = {}
  local last_table

  for _, ch in ipairs(changes) do
    if #lines > 0 and (ch.kind == 'create_table' or ch.table ~= last_table) then
      lines[#lines + 1] = ''
    end

    vim.list_extend(lines, ch.sql)
    last_table = ch.table
  end

  return lines
end

return M
