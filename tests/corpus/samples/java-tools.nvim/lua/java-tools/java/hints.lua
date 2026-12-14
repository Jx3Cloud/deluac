---@mod java-tools.java.hints a Java rule set as diagnostics and quick fixes
---
---@brief [[
---What the tools that check Java with rules share: a rule set run over a buffer once per text, its
---problems as diagnostics, a quick fix for the one under the cursor and one code action that
---applies every fix that is safe in the whole file.
---
---A tool gives `collect`, which runs its rules and answers with problems in file offsets, and
---`key`, which names what the answer depends on besides the text. The answer is kept per buffer
---until the key changes, the buffer goes away, or a new text comes in. Ranges, diagnostics, the
---edit of a fix and the fix-all are made when first asked for, so a request that only wants the
---diagnostics never builds an edit.
---@brief ]]

local fixes = require('java-tools.java.fixes')
local lsputil = require('java-tools.java.lsputil')

local M = {}

---@class java-tools.java.hints.Spec
---@field source string `source` of the diagnostics.
---@field title string Title of the fix-all action, like `Modernize this file`.
---@field key fun(ctx: java-tools.server.Ctx): string What the problems depend on besides the text.
---@field collect fun(ctx: java-tools.server.Ctx): table[] Problems `{ s, e, severity, message, code, fix? }`.

---@class java-tools.java.hints.Entry
---@field key string
---@field problems table[] Problems with their `range`.
---@field diagnostics? lsp.Diagnostic[]
---@field all? { title: string, kind: string, edit: table, count: integer }|false

---A provider for a rule set.
---@param spec java-tools.java.hints.Spec
---@return table provider `diagnostics`, `fix_all` and `code_actions`, each taking the server context.
function M.new(spec)
  local cache = require('java-tools.core.server').track {} ---@type table<integer, java-tools.java.hints.Entry>
  local provider = {}

  ---@param ctx java-tools.server.Ctx
  ---@return java-tools.java.hints.Entry
  local function entry(ctx)
    local key = ('%d:%s'):format(ctx.tick, spec.key(ctx))
    local hit = cache[ctx.buf]

    if hit and hit.key == key then
      return hit
    end

    local list = spec.collect(ctx)

    for _, p in ipairs(list) do
      p.range = lsputil.range(ctx.starts, ctx.lines, p.s, p.e + 1)
    end

    cache[ctx.buf] = { key = key, problems = list }

    return cache[ctx.buf]
  end

  ---@param p table
  ---@return lsp.Diagnostic
  local function diagnostic(p)
    return { range = p.range, severity = p.severity, message = p.message, code = p.code, source = spec.source }
  end

  function provider.diagnostics(ctx)
    if ctx.filetype ~= 'java' then
      return nil
    end

    local e = entry(ctx)

    if not e.diagnostics then
      e.diagnostics = vim.tbl_map(diagnostic, e.problems)
    end

    return e.diagnostics
  end

  function provider.fix_all(ctx)
    local e = entry(ctx)

    if e.all == nil then
      local taken, count, imports = fixes.merge(e.problems)
      local title = count == 1 and ('%s (1 change)'):format(spec.title) or ('%s (%d changes)'):format(spec.title, count)

      e.all = count > 0
          and {
            title = title,
            kind = 'source.fixAll',
            edit = fixes.workspace_edit(ctx, taken, imports),
            count = count,
          }
        or false
    end

    return e.all or nil
  end

  function provider.code_actions(ctx, range)
    if ctx.filetype ~= 'java' then
      return nil
    end

    local out = {}

    for _, p in ipairs(entry(ctx).problems) do
      if p.fix and lsputil.overlaps(p.range, range) then
        out[#out + 1] = {
          title = p.fix.title,
          kind = 'quickfix',
          diagnostics = { diagnostic(p) },
          edit = fixes.workspace_edit(ctx, p.fix.edits, p.fix.imports),
        }
      end
    end

    local all = provider.fix_all(ctx)

    if all then
      out[#out + 1] = { title = all.title, kind = all.kind, edit = all.edit }
    end

    return out
  end

  return provider
end

return M
