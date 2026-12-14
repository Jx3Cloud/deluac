---@mod java-tools.tools.flyway.sqlcomplete SQL completion
---
---@brief [[
---Completes table and column names in SQL from a replayed schema: in migrations, in
---schema.sql and in native queries. Aliases (`FROM users u`) resolve to their table.
---@brief ]]

local statement = require('java-tools.sql.statement')

local M = {}

---Table names and aliases in the statement around `offset`, lower case and without
---their schema.
---@param text string
---@param offset integer
---@return table<string, string> alias -> table, string[] tables in the statement
local function statement_tables(text, offset)
  local map, list = statement.tables(statement.around(text, offset))
  local aliases, tables = {}, {}

  local function plain(name)
    return (name:match('([^.]+)$') or name):lower()
  end

  for alias, name in pairs(map) do
    aliases[alias] = plain(name)
  end

  for _, name in ipairs(list) do
    tables[#tables + 1] = plain(name)
  end

  return aliases, tables
end

---Completions at `offset` in SQL text.
---@param schema java-tools.sql.Schema
---@param text string
---@param offset integer cursor sits before text[offset]
---@return { label: string, kind: integer, detail?: string, doc?: string }[] items, integer word_start
function M.complete(schema, text, offset)
  local kinds = vim.lsp.protocol.CompletionItemKind
  local before = text:sub(1, offset - 1)
  local word = before:match('[%w_]*$') or ''
  local word_start = offset - #word
  local items = {}
  local aliases, tables = statement_tables(text, offset)

  local function columns_of(tbl)
    local t = schema.tables[tbl]

    if not t then
      return
    end

    for _, c in ipairs(t.columns) do
      items[#items + 1] = {
        label = c.name,
        kind = kinds.Field,
        detail = c.type .. (c.nullable and '' or ' not null') .. (c.pk and ' pk' or ''),
        doc = ('%s.%s\n\n%s'):format(t.name, c.name, c.origin and vim.fs.basename(c.origin.file) or ''),
      }
    end
  end

  local qual = before:sub(1, word_start - 1):match('([%w_]+)%.$')

  if qual then
    columns_of(aliases[qual:lower()] or qual:lower())
    return items, word_start
  end

  local prev = (before:sub(1, word_start - 1):match('([%w_]+)%s*$') or ''):upper()
  local prev2 = (before:sub(1, word_start - 1):match('([%w_]+)%s+[%w_]+%s*$') or ''):upper()

  local wants_table = prev == 'FROM'
    or prev == 'JOIN'
    or prev == 'UPDATE'
    or prev == 'INTO'
    or prev == 'REFERENCES'
    or (prev == 'TABLE' and prev2 ~= 'CREATE')
    or (prev == 'EXISTS' and before:upper():match('TABLE%s+IF%s+EXISTS%s*$'))
    or (prev == 'ON' and before:upper():match('INDEX[%s%w_]*ON%s*$'))

  if wants_table then
    for _, t in pairs(schema.tables) do
      items[#items + 1] = {
        label = t.name,
        kind = kinds.Class,
        detail = ('table, %d columns'):format(#t.columns),
        doc = table.concat(
          vim.tbl_map(function(c)
            return c.name .. ' ' .. c.type
          end, t.columns),
          '\n'
        ),
      }
    end

    return items, word_start
  end

  -- ALTER TABLE x DROP COLUMN | / ALTER COLUMN | / RENAME COLUMN |
  local altered = before:upper():match('ALTER%s+TABLE%s+[IF%s]*[EXISTS%s]*["`]?([%w_.]+)["`]?[^;]*$')

  if altered then
    altered = altered:match('([^.]+)$'):lower()
  end

  if altered and (prev == 'COLUMN' or prev == 'DROP' or prev == 'ALTER' or prev == 'RENAME') then
    columns_of(altered)
    return items, word_start
  end

  for _, t in ipairs(tables) do
    columns_of(t)
  end

  if altered then
    columns_of(altered)
  end

  for a, t in pairs(aliases) do
    if a ~= t then
      items[#items + 1] = { label = a, kind = kinds.Variable, detail = 'alias of ' .. t }
    end
  end

  local upper = word == '' or word:match('^%u') ~= nil

  for _, kw in ipairs(statement.KEYWORDS) do
    items[#items + 1] = { label = upper and kw or kw:lower(), kind = kinds.Keyword }
  end

  return items, word_start
end

---The table or column name at `offset` and what it refers to.
---@param schema java-tools.sql.Schema
---@param text string
---@param offset integer
---@return { table: java-tools.sql.Table, column?: java-tools.sql.Column }|nil
function M.at(schema, text, offset)
  local s = offset

  while s > 1 and text:sub(s - 1, s - 1):match('[%w_]') do
    s = s - 1
  end

  local e = offset

  while e <= #text and text:sub(e, e):match('[%w_]') do
    e = e + 1
  end

  local word = text:sub(s, e - 1):lower()

  if word == '' then
    return nil
  end

  local qual = text:sub(1, s - 1):match('([%w_]+)%.$')
  local aliases, tables = statement_tables(text, offset)

  if qual then
    local t = schema.tables[aliases[qual:lower()] or qual:lower()]

    if t and t.by_name[word] then
      return { table = t, column = t.by_name[word] }
    end
  end

  if schema.tables[word] then
    return { table = schema.tables[word] }
  end

  local altered = text:sub(1, offset):upper():match('ALTER%s+TABLE%s+[IF%s]*[EXISTS%s]*["`]?([%w_.]+)["`]?[^;]*$')

  if altered then
    tables[#tables + 1] = altered:match('([^.]+)$'):lower()
  end

  for _, tn in ipairs(tables) do
    local t = schema.tables[tn]

    if t and t.by_name[word] then
      return { table = t, column = t.by_name[word] }
    end
  end
end

return M
