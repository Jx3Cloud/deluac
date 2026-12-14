---@mod java-tools.tools.liquibase.provider changelog language features
---
---@brief [[
---Completion, hover and go-to in YAML and XML changelogs:
---
---  - change types under `changes:` or inside `<changeSet>`
---  - attributes of the change, column or constraints the cursor is in
---  - table names after tableName-like attributes, and columns of that table
---    after columnName-like ones, from the schema the changelogs build
---  - column types after `type:`
---  - hover and go-to on a table or column name: where the changelogs created it
---@brief ]]

local c = require('java-tools.tools.liquibase.provider.common')
local lsputil = require('java-tools.java.lsputil')
local spec = require('java-tools.tools.liquibase.spec')

local M = {}

---@param ctx java-tools.server.Ctx
---@return boolean
function M.applies(ctx)
  if not (ctx.filetype == 'yaml' or ctx.filetype == 'xml') then
    return false
  end

  if not require('java-tools.core.project').get(ctx.root).uses.liquibase then
    return false
  end

  local head = table.concat(ctx.lines, '\n', 1, math.min(#ctx.lines, 15))

  return head:find('databaseChangeLog', 1, true) ~= nil
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  if not M.applies(ctx) then
    return nil
  end

  local out = ctx.filetype == 'yaml' and require('java-tools.tools.liquibase.provider.yaml').completion(ctx)
    or require('java-tools.tools.liquibase.provider.xml').completion(ctx)

  -- Attribute names in XML insert a snippet with the cursor inside the quotes.
  if out and ctx.filetype == 'xml' then
    for _, it in ipairs(out) do
      if it.textEdit.newText:find('$1', 1, true) then
        it.insertTextFormat = 2
      end
    end
  end

  return out
end

---The table or column name under the cursor, by the attribute it is the value of.
---@param ctx java-tools.server.Ctx
---@return { table: java-tools.sql.Table, column?: java-tools.sql.Column }|nil
local function hit_at(ctx)
  local line = ctx.line
  local col = ctx.col + 1
  local s, e = 1, 0

  -- The word under the cursor.
  for ws, we in line:gmatch('()[%w_]+()') do
    if ws <= col and col <= we then
      s, e = ws, we - 1
      break
    end
  end

  if e == 0 then
    return nil
  end

  local word = line:sub(s, e)
  local before = line:sub(1, s - 1)
  local attr = before:match('([%w_]+)%s*[:=]%s*["\']?[%w_.,%s]*$')
  local sc = c.schema(ctx)

  if not attr then
    return nil
  end

  if spec.TABLE_ATTRS[attr] then
    local t = sc.tables[word:lower()]
    return t and { table = t }
  end

  local tattr = spec.COLUMN_ATTRS[attr] or (attr == 'name' and 'tableName')

  if tattr then
    local tname

    if ctx.filetype == 'xml' then
      tname = line:match(tattr .. '%s*=%s*["\']([%w_.]+)')
    else
      local _, crow = require('java-tools.tools.liquibase.provider.yaml').change(ctx.lines, ctx.row)
      tname = crow and require('java-tools.tools.liquibase.provider.yaml').sibling(ctx.lines, crow, tattr)
    end

    local t = tname and sc.tables[tname:lower()]
    local column = t and t.by_name[word:lower()]

    return column and { table = t, column = column }
  end
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  if not M.applies(ctx) then
    return nil
  end

  local hit = hit_at(ctx)

  return hit and require('java-tools.tools.flyway.provider').describe(hit, ctx.root)
end

---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  if not M.applies(ctx) then
    return nil
  end

  local hit = hit_at(ctx)

  if not hit then
    return nil
  end

  local o = (hit.column or hit.table).origin

  return { lsputil.location(o.file, o.row, o.col) }
end

return M
