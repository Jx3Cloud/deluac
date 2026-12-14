---@mod java-tools.tools.liquibase.provider.common helpers the changelog providers share

local lsputil = require('java-tools.java.lsputil')
local spec = require('java-tools.tools.liquibase.spec')

local M = {}

M.kinds = vim.lsp.protocol.CompletionItemKind

---@param ctx java-tools.server.Ctx
---@return java-tools.sql.Schema
function M.schema(ctx)
  return (require('java-tools.tools.liquibase.replay').get(ctx.root))
end

---@param list string[]
---@param kind integer
---@param range lsp.Range
---@param fmt? fun(s: string): string insert text
---@param doc? fun(s: string): string|nil
function M.items(list, kind, range, fmt, doc)
  local out = {}

  for i, s in ipairs(list) do
    out[#out + 1] = lsputil.item({
      label = s,
      kind = kind,
      insert = fmt and fmt(s) or s,
      doc = doc and doc(s) or nil,
      sort = ('%04d'):format(i),
    }, range)
  end

  return out
end

function M.table_names(s)
  local out = {}

  for _, t in pairs(s.tables) do
    out[#out + 1] = t.name
  end

  table.sort(out)

  return out
end

function M.column_names(s, tname)
  local t = tname and s.tables[tname:lower():match('([^.]+)$')]
  local out = {}

  for _, c in ipairs(t and t.columns or {}) do
    out[#out + 1] = c.name
  end

  return out
end

function M.change_doc(name)
  local c = spec.CHANGES[name]
  return c and ('**' .. name .. '**\n\n' .. c.doc) or nil
end

return M
