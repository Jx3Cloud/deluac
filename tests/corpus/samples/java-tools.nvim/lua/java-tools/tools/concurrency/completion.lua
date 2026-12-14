---@mod java-tools.tools.concurrency.completion completion of the structured concurrency API
---
---@brief [[
---After `Joiner.` and `StructuredTaskScope.` the members that exist on the project's
---Java: the Joiner factories and `open` from Java 25, the ShutdownOn* classes before.
---@brief ]]

local facts = require('java-tools.tools.concurrency.facts')
local lsputil = require('java-tools.java.lsputil')

local M = {}

local METHOD = vim.lsp.protocol.CompletionItemKind.Method
local CLASS = vim.lsp.protocol.CompletionItemKind.Class

local JOINERS = {
  { 'awaitAllSuccessfulOrThrow()', 'Wait for all subtasks, fail if one fails. What open() uses.' },
  { 'allSuccessfulOrThrow()', 'Wait for all subtasks and return their results, or fail if one fails.' },
  { 'ANY', 'Return the first result and cancel the rest, or fail if none succeeds.' },
  { 'awaitAll()', 'Wait for all subtasks, whatever they do.' },
  { 'allUntil(${1:predicate})', 'Wait until the predicate says to stop, then cancel the rest.' },
}

---Items for what comes after `receiver.`, or nil.
---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@param major integer|nil
---@return lsp.CompletionItem[]|nil
local function members(ctx, range, major)
  local receiver = ctx.before:match('([%w_]+)%.[%w_]*$')
  local items = {}

  if receiver == 'Joiner' and facts.open_api(major) then
    for _, j in ipairs(JOINERS) do
      j = j[1] == 'ANY' and { facts.any_joiner(major) .. '()', j[2] } or j
      local label = j[1]:match('^[%w]+')
      table.insert(
        items,
        lsputil.item(
          { label = label, kind = METHOD, detail = 'Joiner', doc = j[2], insert = j[1], snippet = true },
          range
        )
      )
    end
  elseif receiver == 'StructuredTaskScope' and facts.structured(major) ~= 'none' then
    if facts.open_api(major) then
      table.insert(
        items,
        lsputil.item({
          label = 'open',
          kind = METHOD,
          detail = 'StructuredTaskScope',
          doc = 'Opens a scope. Close it with try-with-resources.',
          insert = 'open($0)',
          snippet = true,
        }, range)
      )
      table.insert(items, lsputil.item({ label = 'Joiner', kind = CLASS, detail = 'StructuredTaskScope' }, range))
    else
      for _, name in ipairs { 'ShutdownOnFailure', 'ShutdownOnSuccess' } do
        table.insert(items, lsputil.item({ label = name, kind = CLASS, detail = 'Removed in Java 25' }, range))
      end
    end
  end

  return #items > 0 and items or nil
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.items(ctx)
  if not ctx.before:match('[%w_]+%.[%w_]*$') then
    return nil
  end

  local word = ctx.before:match('%.([%w_]*)$')
  local range =
    { start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #word), ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col) }
  local major = require('java-tools.core.version').java(require('java-tools.core.project').get(ctx.root).java_version)

  return members(ctx, range, major)
end

return M
