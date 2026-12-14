---@mod java-tools.tools.jpa.provider.completion JPA completion
---
---@brief [[
---Completion inside query strings and for Spring Data query method names in
---repository interfaces.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local common = require('java-tools.tools.jpa.provider.common')

local model = common.model
local schema = common.schema
local enabled = common.enabled
local query_at = common.query_at
local repo_of = common.repo_of

local M = {}

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  if ctx.filetype ~= 'java' or not enabled(ctx) then
    return nil
  end

  local queries = require('java-tools.tools.jpa.queries')
  local q, off, starts, pos

  if lsputil.maybe_in_string(ctx) then
    q, off, starts, pos = query_at(ctx)
  end

  local m = model(ctx)

  if q and q.kind == 'named-ref' then
    local range = lsputil.range(starts, ctx.lines, queries.to_buffer(q, 1), queries.to_buffer(q, #q.text + 1))
    local out = {}

    for name, nq in pairs(require('java-tools.tools.jpa.named').all(m)) do
      out[#out + 1] = lsputil.item({
        label = name,
        kind = vim.lsp.protocol.CompletionItemKind.Constant,
        detail = nq.native and 'native query' or 'JPQL',
        doc = '```sql\n' .. nq.query .. '\n```',
      }, range)
    end

    return out
  end

  if q then
    local items, word_start

    -- A :#{...} or ?#{...} expression belongs to SpEL, which completes it.
    for _, seg in ipairs(require('java-tools.tools.spring.spel.sites').segments(q.text, 'query')) do
      if off >= seg.s and (seg.open or off <= seg.e + 1) then
        return nil
      end
    end

    if q.native then
      local s = schema(ctx.root)

      if not s then
        return nil
      end

      items, word_start = require('java-tools.tools.flyway.sqlcomplete').complete(s, q.text, off)
    else
      items, word_start = require('java-tools.tools.jpa.jpql').complete(m, q.text, off)
    end

    local range = lsputil.range(starts, ctx.lines, queries.to_buffer(q, word_start), pos)
    local out = {}

    for i, it in ipairs(items) do
      it.sort = ('%04d'):format(i)
      out[#out + 1] = lsputil.item(it, range)
    end

    return out
  end

  -- Query method names in a repository interface.
  local word = ctx.before:match('([%a_][%w_]*)$')

  if not word or word == '' then
    return nil
  end

  local repo, ent = repo_of(m, ctx.path)

  if not (repo and ent) then
    return nil
  end

  -- Only where a method name goes: after a return type, or at the start of a line.
  local lead = ctx.before:sub(1, #ctx.before - #word)

  if not (lead:match('^%s*$') or lead:match('[%w_>%]?]%s+$')) or lead:match('[=(.]') then
    return nil
  end

  local derived = require('java-tools.tools.jpa.derived')
  local list = derived.complete(m, ent, word)

  if #list == 0 then
    return nil
  end

  local range = {
    start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #word),
    ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col),
  }
  local out = {}
  local kinds = vim.lsp.protocol.CompletionItemKind

  for i, it in ipairs(list) do
    out[#out + 1] = lsputil.item({
      label = it.label,
      kind = kinds.Method,
      detail = it.detail,
      sort = ('%04d'):format(i),
      doc = ('Spring Data query method on **%s**'):format(ent.class),
    }, range)
  end

  return out
end

return M
