---@mod java-tools.tools.database.browser.ddl table DDL
---
---@brief [[
---The CREATE TABLE of a table: the database's own when it has a command for it
---(MySQL and MariaDB), otherwise built from the driver's metadata.
---@brief ]]

local jdbc = require('java-tools.tools.database.jdbc')
local str = require('java-tools.tools.database.browser.load').str

local M = {}

---Builds CREATE TABLE text from metadata, for databases without a DDL command.
---@param b java-tools.db.Browser
---@param node java-tools.db.Node
---@param cb fun(text: string)
function M.ddl(b, node, cb)
  local src = node.src --[[@as java-tools.db.Source]]
  local info = jdbc.connected(b.root, src.id) or {}
  local product = (info.product or ''):lower()
  local name = (node.schema or node.catalog) and ((node.schema or node.catalog) .. '.' .. node.table) or node.table

  if product:find('mysql') or product:find('mariadb') then
    jdbc.query(b.root, src, 'SHOW CREATE TABLE ' .. name, 1, function(res)
      local row = res.ok and res.results[1] and res.results[1].rows[1]
      cb(row and tostring(row[2]) .. ';' or ('-- ' .. tostring(res.error)))
    end)

    return
  end

  local args = { catalog = node.catalog, schema = node.schema, table = node.table }

  jdbc.meta(b.root, src, 'columns', args, function(cres)
    jdbc.meta(b.root, src, 'keys', args, function(kres)
      local lines = { 'CREATE TABLE ' .. name .. ' (' }
      local defs = {}

      for _, c in ipairs(cres.columns or {}) do
        local t = str(c.type_name) or ''
        local size = str(c.column_size)

        -- SQL Server reports its (max) types with a huge size.
        if size and tonumber(size) and tonumber(size) >= 1073741823 then
          size = 'max'
        end

        if size and (t:upper():match('CHAR') or t:upper():match('BINARY')) then
          t = t .. '(' .. size .. ')'
        elseif size and (t:upper():match('NUMERIC') or t:upper():match('DECIMAL')) then
          t = t .. '(' .. size .. ',' .. (str(c.decimal_digits) or '0') .. ')'
        elseif size and t:upper() == 'NUMBER' and tonumber(size) and tonumber(size) > 0 then
          -- Oracle: a scale of -127 or none means a plain NUMBER(p).
          local scale = tonumber(str(c.decimal_digits) or '0') or 0
          t = scale > 0 and ('NUMBER(%s,%d)'):format(size, scale) or ('NUMBER(%s)'):format(size)
        end

        local def = '    ' .. str(c.column_name) .. ' ' .. t

        if str(c.is_nullable) == 'NO' then
          def = def .. ' NOT NULL'
        end

        if str(c.column_def) then
          def = def .. ' DEFAULT ' .. str(c.column_def)
        end

        table.insert(defs, def)
      end

      local pk = {}

      for _, k in ipairs(kres.primary or {}) do
        table.insert(pk, str(k.column_name))
      end

      if #pk > 0 then
        table.insert(defs, '    PRIMARY KEY (' .. table.concat(pk, ', ') .. ')')
      end

      local fks = {}
      local fk_order = {}

      for _, k in ipairs(kres.imported or {}) do
        local fk = str(k.fk_name) or ('fk_' .. str(k.fkcolumn_name))

        if not fks[fk] then
          fks[fk] = { from = {}, to = {}, table = str(k.pktable_name), schema = str(k.pktable_schem) }
          table.insert(fk_order, fk)
        end

        table.insert(fks[fk].from, str(k.fkcolumn_name))
        table.insert(fks[fk].to, str(k.pkcolumn_name))
      end

      for _, fk in ipairs(fk_order) do
        local f = fks[fk]
        table.insert(
          defs,
          ('    CONSTRAINT %s FOREIGN KEY (%s) REFERENCES %s (%s)'):format(
            fk,
            table.concat(f.from, ', '),
            f.table,
            table.concat(f.to, ', ')
          )
        )
      end

      table.insert(lines, table.concat(defs, ',\n'))
      table.insert(lines, ');')
      cb(table.concat(lines, '\n'))
    end)
  end)
end

return M
