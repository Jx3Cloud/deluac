---@mod java-tools.tools.flyway.schema.alter ALTER TABLE
---
---@brief [[
---Replays the actions of ALTER TABLE: ADD, DROP, RENAME and the column changes of
---ALTER, MODIFY and CHANGE.
---@brief ]]

local columns = require('java-tools.tools.flyway.schema.columns')
local model = require('java-tools.tools.flyway.schema.model')
local reader = require('java-tools.tools.flyway.schema.reader')

local M = {}

---ADD [COLUMN] or ADD of a constraint.
---@param tbl java-tools.sql.Table
---@param st java-tools.sql.Token[]
---@param s integer index of the ADD keyword
---@param stop integer index after the action
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
local function add_action(tbl, st, s, stop, origin_of)
  local k = s + 1

  if st[k] and st[k].u == 'COLUMN' then
    k = k + 1
  end

  if st[k] and st[k].u == 'IF' then
    k = k + 3
  end

  if columns.is_constraint_start(st[k]) then
    columns.constraint(tbl, st, k, stop)
  elseif st[k] and (st[k].u == 'INDEX' or st[k].u == 'KEY') then
    -- MySQL ADD INDEX
  elseif st[k] then
    local col = columns.parse(st, k, stop, origin_of(st[k], 'add column'))

    if col then
      columns.add(tbl, col)
    end
  end
end

---DROP [COLUMN].
---@param tbl java-tools.sql.Table
---@param st java-tools.sql.Token[]
---@param s integer index of the DROP keyword
local function drop_action(tbl, st, s)
  local k = s + 1

  if st[k] and st[k].u == 'COLUMN' then
    k = k + 1
  end

  if st[k] and st[k].u == 'IF' then
    k = k + 2
  end

  if st[k] and st[k].u ~= 'CONSTRAINT' and st[k].u ~= 'PRIMARY' and st[k].u ~= 'FOREIGN' then
    local cname = st[k].v:lower()

    if tbl.by_name[cname] then
      tbl.by_name[cname] = nil

      for idx, c in ipairs(tbl.columns) do
        if c.name:lower() == cname then
          table.remove(tbl.columns, idx)
          break
        end
      end
    end
  end
end

---RENAME TO and RENAME [COLUMN].
---@param schema java-tools.sql.Schema
---@param tbl java-tools.sql.Table
---@param key string key of the table in the schema
---@param st java-tools.sql.Token[]
---@param s integer index of the RENAME keyword
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
---@return string key of the table after the action
local function rename_action(schema, tbl, key, st, s, origin_of)
  local k = s + 1

  if st[k] and st[k].u == 'TO' then
    local to = reader.read_name(st, k + 1)

    if to then
      schema.tables[key] = nil
      tbl.name = to:match('([^.]+)$')
      schema.tables[model.norm(to)] = tbl
      key = model.norm(to)
    end
  else
    if st[k] and st[k].u == 'COLUMN' then
      k = k + 1
    end

    local from = st[k] and st[k].v:lower()
    local to = st[k + 2] and st[k + 1] and st[k + 1].u == 'TO' and st[k + 2].v

    if from and to and tbl.by_name[from] then
      local col = tbl.by_name[from]
      tbl.by_name[from] = nil
      col.name = to
      tbl.by_name[to:lower()] = col
      table.insert(col.history, origin_of(st[k], 'rename column'))
    end
  end

  return key
end

---ALTER, MODIFY and CHANGE of a column.
---@param tbl java-tools.sql.Table
---@param st java-tools.sql.Token[]
---@param s integer index of the ALTER, MODIFY or CHANGE keyword
---@param stop integer index after the action
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
local function column_action(tbl, st, s, stop, origin_of)
  local a = st[s]
  local k = s + 1

  if st[k] and st[k].u == 'COLUMN' then
    k = k + 1
  end

  local cname = st[k] and st[k].v:lower()
  local col = cname and tbl.by_name[cname]

  if a.u == 'MODIFY' and col then
    local nc = columns.parse(st, k, stop, col.origin)

    if nc then
      nc.history = col.history
      table.insert(nc.history, origin_of(st[k], 'modify column'))
      columns.add(tbl, nc)
    end
  elseif a.u == 'CHANGE' and col then
    local nc = columns.parse(st, k + 1, stop, col.origin)

    if nc then
      tbl.by_name[cname] = nil

      for idx, c in ipairs(tbl.columns) do
        if c == col then
          tbl.columns[idx] = nc
        end
      end

      tbl.by_name[nc.name:lower()] = nc
      nc.history = col.history
      table.insert(nc.history, origin_of(st[k], 'change column'))
    end
  elseif col then
    table.insert(col.history, origin_of(st[k], 'alter column'))
    local w = st[k + 1]
    local w2 = st[k + 2]

    if w and (w.u == 'TYPE' or (w.u == 'SET' and w2 and w2.u == 'DATA')) then
      local ts = w.u == 'TYPE' and k + 2 or k + 4
      local te = ts

      while te < stop and st[te].u ~= 'USING' and st[te].u ~= 'COLLATE' do
        te = te + 1
      end

      col.type = reader.join(st, ts, te - 1)
    elseif w and w.u == 'SET' and w2 and w2.u == 'NOT' then
      col.nullable = false
    elseif w and w.u == 'DROP' and w2 and w2.u == 'NOT' then
      col.nullable = true
    elseif w and w.u == 'SET' and w2 and w2.u == 'DEFAULT' then
      col.default = reader.join(st, k + 3, stop - 1)
    elseif w and w.u == 'DROP' and w2 and w2.u == 'DEFAULT' then
      col.default = nil
    end
  end
end

---Applies an ALTER TABLE statement to the schema.
---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
function M.alter_table(schema, st, origin_of)
  local i = 3

  if st[i] and st[i].u == 'IF' then
    i = i + 2
  end

  if st[i] and st[i].u == 'ONLY' then
    i = i + 1
  end

  local name
  name, i = reader.read_name(st, i)

  if not name then
    return
  end

  local key = model.norm(name)
  local tbl = schema.tables[key]

  if not tbl then
    return
  end

  table.insert(tbl.history, origin_of(st[1], 'alter table'))

  -- Actions separated by top-level commas.
  while st[i] do
    local s = i
    local depth = 0

    while st[i] do
      if st[i].v == '(' then
        depth = depth + 1
      elseif st[i].v == ')' then
        depth = depth - 1
      elseif st[i].v == ',' and depth == 0 then
        break
      end

      i = i + 1
    end

    local stop = i
    local a = st[s]

    if a.u == 'ADD' then
      add_action(tbl, st, s, stop, origin_of)
    elseif a.u == 'DROP' then
      drop_action(tbl, st, s)
    elseif a.u == 'RENAME' then
      key = rename_action(schema, tbl, key, st, s, origin_of)
    elseif a.u == 'ALTER' or a.u == 'MODIFY' or a.u == 'CHANGE' then
      column_action(tbl, st, s, stop, origin_of)
    end

    i = stop + 1
  end
end

return M
