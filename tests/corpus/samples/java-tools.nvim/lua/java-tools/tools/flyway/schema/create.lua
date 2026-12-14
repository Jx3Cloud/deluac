---@mod java-tools.tools.flyway.schema.create CREATE statements
---
---@brief [[
---Replays CREATE TABLE, CREATE INDEX and CREATE SEQUENCE.
---@brief ]]

local columns = require('java-tools.tools.flyway.schema.columns')
local model = require('java-tools.tools.flyway.schema.model')
local reader = require('java-tools.tools.flyway.schema.reader')

local M = {}

---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
---@param i integer index of the TABLE keyword
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
local function create_table(schema, st, i, origin_of)
  i = i + 1

  if st[i] and st[i].u == 'IF' then
    i = i + 3
  end

  local name
  name, i = reader.read_name(st, i)

  if not name or not st[i] or st[i].v ~= '(' then
    return
  end

  local key = model.norm(name)
  local origin = origin_of(st[i - 1], 'create table')
  local tbl = {
    name = name:match('([^.]+)$'),
    columns = {},
    by_name = {},
    pk = {},
    indexes = {},
    origin = origin,
    history = { origin },
  }
  schema.tables[key] = tbl

  -- Each comma-separated item inside the parens.
  local stop = reader.skip_parens(st, i) - 1
  local k = i + 1

  while k < stop do
    local item_start = k
    local depth = 0

    while k < stop do
      if st[k].v == '(' then
        depth = depth + 1
      elseif st[k].v == ')' then
        depth = depth - 1
      elseif st[k].v == ',' and depth == 0 then
        break
      end

      k = k + 1
    end

    if columns.is_constraint_start(st[item_start]) then
      columns.constraint(tbl, st, item_start, k)
    elseif st[item_start].u == 'INDEX' or st[item_start].u == 'KEY' then
      -- MySQL inline index
    else
      local col = columns.parse(st, item_start, k, origin_of(st[item_start], 'create column'))

      if col then
        columns.add(tbl, col)
      end
    end

    k = k + 1
  end
end

---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
---@param i integer index of the INDEX keyword, or of UNIQUE before it
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
local function create_index(schema, st, i, origin_of)
  local unique = st[i].u == 'UNIQUE'
  i = i + (unique and 2 or 1)

  if st[i] and st[i].u == 'CONCURRENTLY' then
    i = i + 1
  end

  if st[i] and st[i].u == 'IF' then
    i = i + 3
  end

  local iname = st[i] and st[i].u ~= 'ON' and st[i].v or nil

  while st[i] and st[i].u ~= 'ON' do
    i = i + 1
  end

  local tname
  tname, i = reader.read_name(st, i + 1)

  while st[i] and st[i].v ~= '(' do
    i = i + 1
  end

  local tbl = tname and schema.tables[model.norm(tname)]

  if tbl and st[i] then
    local cols = reader.name_list(st, i)
    tbl.indexes[#tbl.indexes + 1] = {
      name = iname or '',
      columns = cols,
      unique = unique,
      origin = origin_of(st[1], 'create index'),
    }

    if unique and #cols == 1 and tbl.by_name[cols[1]] then
      tbl.by_name[cols[1]].unique = true
    end
  end
end

---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
---@param i integer index of the SEQUENCE keyword
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
local function create_sequence(schema, st, i, origin_of)
  i = i + 1

  if st[i] and st[i].u == 'IF' then
    i = i + 3
  end

  local name = reader.read_name(st, i)

  if name then
    schema.sequences[model.norm(name)] = origin_of(st[i], 'create sequence')
  end
end

---Applies a CREATE statement to the schema.
---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
function M.create(schema, st, origin_of)
  local i = 2

  -- CREATE [OR REPLACE] [GLOBAL|LOCAL] [TEMPORARY|TEMP|UNLOGGED] TABLE
  while
    st[i]
    and (
      st[i].u == 'OR'
      or st[i].u == 'REPLACE'
      or st[i].u == 'TEMPORARY'
      or st[i].u == 'TEMP'
      or st[i].u == 'UNLOGGED'
      or st[i].u == 'GLOBAL'
      or st[i].u == 'LOCAL'
    )
  do
    i = i + 1
  end

  if st[i] and st[i].u == 'TABLE' then
    create_table(schema, st, i, origin_of)
  elseif st[i] and (st[i].u == 'INDEX' or (st[i].u == 'UNIQUE' and st[i + 1] and st[i + 1].u == 'INDEX')) then
    create_index(schema, st, i, origin_of)
  elseif st[i] and st[i].u == 'SEQUENCE' then
    create_sequence(schema, st, i, origin_of)
  end
end

return M
