---@mod java-tools.tools.templates.complete completion items for templates
---
---@brief [[
---Turns the cursor's context into live template, postfix and user template items.
---Answers nil fast when nothing fits, since it runs on every completion request.
---@brief ]]

local context = require('java-tools.tools.templates.context')
local imports = require('java-tools.java.imports')
local lsputil = require('java-tools.java.lsputil')

local M = {}

local SNIPPET = vim.lsp.protocol.CompletionItemKind.Snippet

---1-based offset of the cursor in the whole text.
---@param ctx java-tools.server.Ctx
---@return integer
local function offset_of(ctx)
  local offset = 1

  for r = 1, ctx.row do
    offset = offset + #(ctx.lines[r] or '') + 1
  end

  return offset + ctx.col
end

---The enclosing class's simple name and declaration row, from the lines above.
---@param ctx java-tools.server.Ctx
---@return string|nil name, integer|nil row
local function enclosing_class(ctx)
  for r = ctx.row, 0, -1 do
    local name = (ctx.lines[r + 1] or ''):match('%f[%w_]class%s+([%a_][%w_]*)')
      or (ctx.lines[r + 1] or ''):match('%f[%w_]record%s+([%a_][%w_]*)')
      or (ctx.lines[r + 1] or ''):match('%f[%w_]enum%s+([%a_][%w_]*)')

    if name then
      return name, r
    end
  end
end

---@param ctx java-tools.server.Ctx
---@param label string
---@param desc string
---@param snippet string
---@param range lsp.Range
---@param filter string
---@param extra lsp.TextEdit[]|nil
---@return lsp.CompletionItem
local function item(ctx, label, desc, snippet, range, filter, names, extra)
  local it = lsputil.item({
    label = label,
    kind = SNIPPET,
    detail = desc,
    doc = '```java\n' .. snippet:gsub('%${%d+:([^}]*)}', '%1'):gsub('%$%d+', '') .. '\n```',
    insert = snippet,
    snippet = true,
    filter = filter,
    sort = '0' .. label,
  }, range)

  local edits = imports.edits(ctx.lines, names or {}, { root = ctx.root })
  vim.list_extend(edits, extra or {})

  if #edits > 0 then
    it.additionalTextEdits = edits
  end

  return it
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
local function postfix_items(ctx)
  local before = ctx.before
  local dot, word = before:match('()%.([%w_]*)$')

  if not dot or dot <= 1 then
    return nil
  end

  local start = require('java-tools.tools.templates.postfix').expression_start(before, dot - 1)

  if not start then
    return nil
  end

  local expr = before:sub(start, dot - 1)

  -- `java.util` in an import or a package name is not an expression.
  if expr:match('^[%l_][%w_]*$') and before:match('^%s*import') then
    return nil
  end

  local range =
    { start = lsputil.pos(ctx.lines, ctx.row, start - 1), ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col) }
  local items = {}

  for _, t in ipairs(require('java-tools.tools.templates.postfix').LIST) do
    if vim.startswith(t.label, word) then
      local snippet, names = t.body(expr)
      table.insert(items, item(ctx, t.label, t.desc, snippet, range, expr .. '.' .. t.label, names))
    end
  end

  return items
end

---@param ctx java-tools.server.Ctx
---@param where 'statement'|'class'
---@param word string
---@return lsp.CompletionItem[]
local function live_items(ctx, where, word)
  local range =
    { start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #word), ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col) }
  local class_name, class_row = enclosing_class(ctx)
  local project = require('java-tools.core.project').get(ctx.root)
  local env = {
    vars = where == 'statement' and context.variables(ctx.lines, ctx.row) or {},
    lombok = project.uses.lombok == true,
    uses = project.uses,
    flavour = require('java-tools.tools.test.libs').flavour(project),
    class_name = class_name,
    class_row = class_row,
    lines = ctx.lines,
    test_source = (ctx.path or ''):find('/src/test/', 1, true) ~= nil,
    java = require('java-tools.core.version').java(project.java_version),
  }
  local items = {}

  for _, t in ipairs(require('java-tools.tools.templates.live').LIST) do
    if
      t.where == where
      and vim.startswith(t.prefix, word)
      and (not t.tests or env.test_source)
      and (not t.needs or env.uses[t.needs])
    then
      local snippet, names, extra = t.body(env)

      if snippet then
        table.insert(items, item(ctx, t.prefix, t.desc, snippet, range, t.prefix, names, extra))
      end
    end
  end

  for _, t in ipairs(require('java-tools.tools.templates.user').list()) do
    if (t.where == 'any' or t.where == where) and vim.startswith(t.prefix, word) then
      table.insert(items, item(ctx, t.prefix, t.desc, t.body, range, t.prefix))
    end
  end

  return items
end

---Template items at the cursor, or nil.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.items(ctx)
  local word_only = ctx.before:match('^%s*([%a_][%w_]*)$')
  local maybe_postfix = ctx.before:match('[%w_)%]"]%.[%w_]*$') ~= nil

  if not word_only and not maybe_postfix then
    return nil
  end

  local where = context.where(ctx.text, offset_of(ctx))

  if where == 'none' or where == 'top' then
    return nil
  end

  if maybe_postfix and where == 'statement' then
    return postfix_items(ctx)
  end

  if word_only then
    return live_items(ctx, where, word_only)
  end
end

return M
