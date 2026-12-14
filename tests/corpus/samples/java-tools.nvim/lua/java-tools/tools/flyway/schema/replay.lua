---@mod java-tools.tools.flyway.schema.replay replaying statements
---
---@brief [[
---Applies statements to a schema: DROP and RENAME of tables and sequences here,
---CREATE and ALTER in their own modules. A statement that fails is recorded in
---`schema.errors` and skipped.
---@brief ]]

local alter = require('java-tools.tools.flyway.schema.alter')
local create = require('java-tools.tools.flyway.schema.create')
local model = require('java-tools.tools.flyway.schema.model')
local reader = require('java-tools.tools.flyway.schema.reader')
local tokenizer = require('java-tools.tools.flyway.schema.tokenizer')

local M = {}

---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
local function drop_table(schema, st)
  local i = 3

  if st[i] and st[i].u == 'IF' then
    i = i + 2
  end

  while st[i] do
    local name
    name, i = reader.read_name(st, i)

    if name then
      schema.tables[model.norm(name)] = nil
    end

    if st[i] and st[i].v == ',' then
      i = i + 1
    else
      break
    end
  end
end

---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
local function drop_sequence(schema, st)
  local i = 3

  if st[i] and st[i].u == 'IF' then
    i = i + 2
  end

  local name = reader.read_name(st, i)

  if name then
    schema.sequences[model.norm(name)] = nil
  end
end

---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
local function rename_table(schema, st)
  local from, i = reader.read_name(st, 3)
  local to = st[i] and st[i].u == 'TO' and reader.read_name(st, i + 1)

  if from and to and schema.tables[model.norm(from)] then
    local tbl = schema.tables[model.norm(from)]
    schema.tables[model.norm(from)] = nil
    tbl.name = to:match('([^.]+)$')
    schema.tables[model.norm(to)] = tbl
  end
end

---Applies one statement to the schema.
---@param schema java-tools.sql.Schema
---@param st java-tools.sql.Token[]
---@param origin_of fun(t: java-tools.sql.Token, action: string): java-tools.sql.Origin
local function apply(schema, st, origin_of)
  local u1, u2 = st[1] and st[1].u, st[2] and st[2].u

  if u1 == 'CREATE' then
    create.create(schema, st, origin_of)
  elseif u1 == 'DROP' and u2 == 'TABLE' then
    drop_table(schema, st)
  elseif u1 == 'DROP' and u2 == 'SEQUENCE' then
    drop_sequence(schema, st)
  elseif u1 == 'RENAME' and u2 == 'TABLE' then
    rename_table(schema, st)
  elseif u1 == 'ALTER' and u2 == 'TABLE' then
    alter.alter_table(schema, st, origin_of)
  end
end

---Replays SQL text into `schema`.
---@param schema java-tools.sql.Schema
---@param text string
---@param file string
function M.replay(schema, text, file)
  local starts = require('java-tools.java.scanner').line_starts(text)
  local rc = require('java-tools.java.scanner').rc

  local function origin_of(t, action)
    local row, col = rc(starts, t and t.s or 1)
    return { file = file, row = row, col = col, action = action }
  end

  for _, st in ipairs(tokenizer.statements(tokenizer.tokenize(text))) do
    local ok, err = pcall(apply, schema, st, origin_of)

    if not ok then
      local row = rc(starts, st[1].s)
      table.insert(schema.errors, { file = file, row = row, message = tostring(err) })
    end
  end
end

return M
