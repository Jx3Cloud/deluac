---@mod java-tools.tools.flyway.schema.columns columns and constraints
---
---@brief [[
---Parses column definitions and table constraints out of CREATE TABLE and ALTER TABLE
---statements and keeps the columns of a table in step.
---@brief ]]

local model = require('java-tools.tools.flyway.schema.model')
local reader = require('java-tools.tools.flyway.schema.reader')

local M = {}

local CONSTRAINT_WORDS = {
  NOT = true,
  NULL = true,
  PRIMARY = true,
  UNIQUE = true,
  DEFAULT = true,
  REFERENCES = true,
  CHECK = true,
  CONSTRAINT = true,
  GENERATED = true,
  AUTO_INCREMENT = true,
  COLLATE = true,
  COMMENT = true,
  IDENTITY = true,
  ON = true,
  AUTOINCREMENT = true,
}

---Parses a column definition from st[i] up to the end index (exclusive).
---@return java-tools.sql.Column|nil
function M.parse(st, i, stop, origin)
  local name
  name, i = reader.read_name(st, i)

  if not name then
    return nil
  end

  -- Type: words and an optional (...) up to the first constraint keyword.
  local ts = i

  while i < stop do
    local t = st[i]

    if t.t == 'ident' and CONSTRAINT_WORDS[t.u] and i > ts then
      break
    end

    if t.v == '(' then
      i = reader.skip_parens(st, i)
    else
      i = i + 1
    end
  end

  local col = {
    name = name,
    type = reader.join(st, ts, i - 1),
    nullable = true,
    pk = false,
    unique = false,
    origin = origin,
    history = { origin },
  }

  while i < stop do
    local t = st[i]

    if t.u == 'NOT' and st[i + 1] and st[i + 1].u == 'NULL' then
      col.nullable = false
      i = i + 2
    elseif t.u == 'NULL' then
      i = i + 1
    elseif t.u == 'PRIMARY' then
      col.pk = true
      col.nullable = false
      i = i + 2
    elseif t.u == 'UNIQUE' then
      col.unique = true
      i = i + 1
    elseif t.u == 'DEFAULT' then
      local ds = i + 1
      i = i + 1

      if st[i] and st[i].v == '(' then
        i = reader.skip_parens(st, i)
      else
        i = i + 1

        -- Function calls and casts: now(), 'x'::text
        while i < stop and (st[i].v == '(' or st[i].v == '::') do
          if st[i].v == '(' then
            i = reader.skip_parens(st, i)
          else
            i = i + 2
          end
        end
      end

      col.default = reader.join(st, ds, i - 1)
    elseif t.u == 'REFERENCES' then
      local tbl
      tbl, i = reader.read_name(st, i + 1)
      local rc

      if st[i] and st[i].v == '(' then
        rc = st[i + 1] and st[i + 1].v
        i = reader.skip_parens(st, i)
      end

      col.references = tbl and { table = model.norm(tbl), column = rc and rc:lower() } or nil
    elseif t.u == 'GENERATED' or t.u == 'AUTO_INCREMENT' or t.u == 'IDENTITY' or t.u == 'AUTOINCREMENT' then
      col.identity = true
      i = i + 1
    elseif t.v == '(' then
      i = reader.skip_parens(st, i)
    else
      i = i + 1
    end
  end

  if col.type:match('serial') then
    col.identity = true
  end

  return col
end

---@param tbl java-tools.sql.Table
---@param col java-tools.sql.Column
function M.add(tbl, col)
  local key = col.name:lower()

  if tbl.by_name[key] then
    for k, c in ipairs(tbl.columns) do
      if c.name:lower() == key then
        tbl.columns[k] = col
      end
    end
  else
    tbl.columns[#tbl.columns + 1] = col
  end

  tbl.by_name[key] = col

  if col.pk and not vim.list_contains(tbl.pk, key) then
    tbl.pk[#tbl.pk + 1] = key
  end
end

---Table-level constraint at st[i] (CONSTRAINT x ..., PRIMARY KEY (...), FOREIGN KEY ..., UNIQUE (...)).
function M.constraint(tbl, st, i, stop)
  if st[i].u == 'CONSTRAINT' then
    i = i + 2
  end

  local t = st[i]

  if not t then
    return
  end

  if t.u == 'PRIMARY' and st[i + 2] and st[i + 2].v == '(' then
    local names = reader.name_list(st, i + 2)

    for _, nm in ipairs(names) do
      if not vim.list_contains(tbl.pk, nm) then
        tbl.pk[#tbl.pk + 1] = nm
      end

      if tbl.by_name[nm] then
        tbl.by_name[nm].pk = true
        tbl.by_name[nm].nullable = false
      end
    end
  elseif t.u == 'FOREIGN' and st[i + 2] and st[i + 2].v == '(' then
    local names, j = reader.name_list(st, i + 2)

    while j < stop and st[j].u ~= 'REFERENCES' do
      j = j + 1
    end

    local ref = reader.read_name(st, j + 1)

    if ref then
      for _, nm in ipairs(names) do
        if tbl.by_name[nm] then
          tbl.by_name[nm].references = { table = model.norm(ref) }
        end
      end
    end
  elseif t.u == 'UNIQUE' then
    local k = i + 1

    while k < stop and st[k].v ~= '(' do
      k = k + 1
    end

    if st[k] then
      local names = reader.name_list(st, k)

      if #names == 1 and tbl.by_name[names[1]] then
        tbl.by_name[names[1]].unique = true
      end
    end
  end
end

function M.is_constraint_start(t)
  return t
    and (t.u == 'CONSTRAINT' or t.u == 'PRIMARY' or t.u == 'FOREIGN' or t.u == 'UNIQUE' or t.u == 'CHECK')
    and true
end

return M
