---@mod java-tools.tools.flyway.provider SQL language features
---
---@brief [[
---Completion, hover and go-to for SQL files of a project: migrations, schema.sql and
---any other .sql under the project. In a migration the schema is the one the earlier
---migrations built, plus what this file did above the cursor.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local schema_mod = require('java-tools.tools.flyway.schema')
local watch = require('java-tools.core.watch')

local M = {}

local earlier = {} ---@type table<string, { path: string, schema: java-tools.sql.Schema }>

---The schema the migrations before `path` build. Replaying them is the cost of a request in a late
---migration, so it is kept until one of them could have changed.
---@param root string
---@param files string[] Migrations in the order they run.
---@param idx integer Position of `path` in them.
---@param path string
---@return java-tools.sql.Schema
local function schema_before(root, files, idx, path)
  local hit = earlier[root]

  if hit and hit.path == path and watch.valid(root, 'migrations-before') then
    return hit.schema
  end

  local s = schema_mod.empty()

  for i = 1, idx - 1 do
    local text = require('java-tools.core.util').file_text(files[i])

    if text then
      schema_mod.replay(s, text, files[i])
    end
  end

  earlier[root] = { path = path, schema = s }
  watch.mark(root, 'migrations-before', vim.list_slice(files, 1, idx - 1))

  return s
end

---Schema as of the cursor in a migration, or the whole schema elsewhere.
---@param ctx java-tools.server.Ctx
---@param upto_cursor boolean
---@return java-tools.sql.Schema
local function schema_for(ctx, upto_cursor)
  local full = schema_mod.get(ctx.root)
  local idx

  for i, f in ipairs(full.files) do
    if f == ctx.path then
      idx = i
    end
  end

  if not idx then
    return full
  end

  -- What the cursor's file adds goes on a copy, so the migrations before it stay as they were.
  local s = vim.deepcopy(schema_before(ctx.root, full.files, idx, ctx.path))

  local text = ctx.text

  if upto_cursor and ctx.row then
    -- Statements before the one the cursor is in.
    local starts = require('java-tools.java.scanner').line_starts(text)
    local pos = (starts[ctx.row + 1] or 1) + ctx.col
    local cut = text:sub(1, pos - 1):match('.*();') or 1
    text = text:sub(1, cut)
  end

  schema_mod.replay(s, text, ctx.path)

  return s
end

---@param ctx java-tools.server.Ctx
local function in_project(ctx)
  return ctx.filetype == 'sql' and ctx.path:match('%.sql$') and ctx.path:find(ctx.root, 1, true) == 1
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  if not in_project(ctx) then
    return nil
  end

  local s = schema_for(ctx, true)
  local starts = require('java-tools.java.scanner').line_starts(ctx.text)
  local pos = lsputil.cursor_offset(ctx, starts)
  local items, word_start = require('java-tools.tools.flyway.sqlcomplete').complete(s, ctx.text, pos)
  local range = lsputil.range(starts, ctx.lines, word_start, pos)
  local out = {}

  for i, it in ipairs(items) do
    it.sort = ('%04d'):format(i)
    out[#out + 1] = lsputil.item(it, range)
  end

  return out
end

---Markdown for a table or column.
---@param hit { table: java-tools.sql.Table, column?: java-tools.sql.Column }
---@param root string
---@return string
function M.describe(hit, root)
  local t = hit.table
  local lines = {}

  if hit.column then
    local c = hit.column
    lines[#lines + 1] = ('**%s.%s** `%s`%s%s'):format(
      t.name,
      c.name,
      c.type,
      c.nullable and '' or ' not null',
      c.pk and ' primary key' or ''
    )

    if c.default then
      lines[#lines + 1] = 'default `' .. c.default .. '`'
    end

    if c.references then
      lines[#lines + 1] = '→ ' .. c.references.table .. (c.references.column and ('.' .. c.references.column) or '')
    end

    lines[#lines + 1] = ''

    for _, o in ipairs(c.history) do
      lines[#lines + 1] = ('- %s in `%s`'):format(o.action, vim.fs.basename(o.file))
    end
  else
    lines[#lines + 1] = ('**%s** · %d columns'):format(t.name, #t.columns)
    lines[#lines + 1] = ''
    lines[#lines + 1] = '| column | type | |'
    lines[#lines + 1] = '|---|---|---|'

    for _, c in ipairs(t.columns) do
      lines[#lines + 1] = ('| %s | %s | %s |'):format(
        c.name,
        c.type,
        (c.pk and 'pk ' or '')
          .. (c.nullable and '' or 'not null ')
          .. (c.references and ('→ ' .. c.references.table) or '')
      )
    end

    lines[#lines + 1] = ''

    for _, o in ipairs(t.history) do
      lines[#lines + 1] = ('- %s in `%s`'):format(o.action, vim.fs.basename(o.file))
    end
  end

  -- Which entity maps it.
  local ok, idx = pcall(require, 'java-tools.java.index')

  if ok and idx.is_built(root) then
    for _, e in pairs(idx.model(root).entities) do
      if e.table:lower() == t.name:lower() then
        lines[#lines + 1] = ''
        lines[#lines + 1] = 'Mapped by **' .. e.class .. '**'
      end
    end
  end

  return table.concat(lines, '\n')
end

---@param ctx java-tools.server.Ctx
---@return { table: java-tools.sql.Table, column?: java-tools.sql.Column }|nil
local function hit_at(ctx)
  local s = schema_for(ctx, false)
  local starts = require('java-tools.java.scanner').line_starts(ctx.text)
  local pos = lsputil.cursor_offset(ctx, starts)

  return require('java-tools.tools.flyway.sqlcomplete').at(s, ctx.text, pos)
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  if not in_project(ctx) then
    return nil
  end

  local hit = hit_at(ctx)

  return hit and M.describe(hit, ctx.root)
end

---Definition of a table or column: where it was created, and the entity that maps it.
---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  if not in_project(ctx) then
    return nil
  end

  local hit = hit_at(ctx)

  if not hit then
    return nil
  end

  local out = {}
  local o = hit.column and hit.column.origin or hit.table.origin

  if not (o.file == ctx.path and o.row == ctx.row) then
    out[#out + 1] = lsputil.location(o.file, o.row, o.col)
  end

  local ok, idx = pcall(require, 'java-tools.java.index')

  if ok then
    for _, e in pairs(idx.model(ctx.root).entities) do
      if e.table:lower() == hit.table.name:lower() then
        if hit.column then
          for _, a in ipairs(e.attributes) do
            if a.column and a.column:lower() == hit.column.name:lower() then
              out[#out + 1] = lsputil.location(a.path, a.field.row, a.field.col)
            end
          end
        else
          out[#out + 1] = lsputil.location(e.path, e.type.row, e.type.col)
        end
      end
    end
  end

  return out
end

return M
