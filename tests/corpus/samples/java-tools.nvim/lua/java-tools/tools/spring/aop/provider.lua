---@mod java-tools.tools.spring.aop.provider AOP language features
---
---@brief [[
---Connects the AOP checks, completion, hover and navigation to the in-process server.
---Everything stays idle in projects that don't use Spring AOP or AspectJ, and the
---diagnostics of a buffer are kept until the buffer or the index changes.
---@brief ]]

local env_mod = require('java-tools.tools.spring.aop.env')
local lsputil = require('java-tools.java.lsputil')

local M = {}

---@param ctx java-tools.server.Ctx
---@return boolean
local function uses_aop(ctx)
  return ctx.filetype == 'java' and require('java-tools.core.project').get(ctx.root).uses.aop == true
end

---@type table<integer, { key: string, problems: java-tools.aop.Problem[] }>
local cache = require('java-tools.core.server').track {}

---The problems of a buffer.
---@param ctx java-tools.server.Ctx
---@return java-tools.aop.Problem[]
local function problems(ctx)
  local env = env_mod.of(ctx)

  if not env then
    return {}
  end

  local key = vim.b[ctx.buf].changedtick .. ':' .. require('java-tools.java.index').get(ctx.root).generation
  local hit = cache[ctx.buf]

  if hit and hit.key == key then
    return hit.problems
  end

  local found = require('java-tools.tools.spring.aop.inspect').expressions(env)
  vim.list_extend(found, require('java-tools.tools.spring.aop.advice').problems(env))
  cache[ctx.buf] = { key = key, problems = found }

  return found
end

---@param ctx java-tools.server.Ctx
---@param p java-tools.aop.Problem
---@param starts integer[]
---@return lsp.Range
local function range_of(ctx, p, starts)
  return lsputil.range(starts, ctx.lines, p.s, p.e + 1)
end

---@param ctx java-tools.server.Ctx
function M.completion(ctx)
  return uses_aop(ctx)
      and lsputil.maybe_in_string(ctx)
      and require('java-tools.tools.spring.aop.complete').completion(ctx)
    or nil
end

---@param ctx java-tools.server.Ctx
function M.hover(ctx)
  return uses_aop(ctx) and require('java-tools.tools.spring.aop.hover').hover(ctx) or nil
end

---@param ctx java-tools.server.Ctx
function M.definition(ctx)
  return uses_aop(ctx) and require('java-tools.tools.spring.aop.navigate').definition(ctx) or nil
end

---@param ctx java-tools.server.Ctx
function M.code_lens(ctx)
  return uses_aop(ctx) and require('java-tools.tools.spring.aop.navigate').code_lens(ctx) or nil
end

---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]|nil
function M.diagnostics(ctx)
  if not uses_aop(ctx) then
    return nil
  end

  local starts = ctx.starts
  local out = {}

  for _, p in ipairs(problems(ctx)) do
    out[#out + 1] =
      { range = range_of(ctx, p, starts), severity = p.severity, message = p.message, code = p.code, source = 'aop' }
  end

  return out
end

---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]|nil
function M.code_actions(ctx, range)
  if not uses_aop(ctx) then
    return nil
  end

  local starts = ctx.starts
  local out = {}

  for _, p in ipairs(problems(ctx)) do
    local at = range_of(ctx, p, starts)

    if p.fix and lsputil.overlaps(at, range) then
      local edits = {}

      for _, e in ipairs(p.fix.edits) do
        table.insert(edits, { range = lsputil.range(starts, ctx.lines, e.s, e.e), newText = e.text })
      end

      vim.list_extend(edits, p.fix.imports and require('java-tools.java.imports').edits(ctx.lines, p.fix.imports) or {})

      out[#out + 1] = {
        title = p.fix.title,
        kind = 'quickfix',
        isPreferred = true,
        diagnostics = { { range = at, severity = p.severity, message = p.message, code = p.code, source = 'aop' } },
        edit = { changes = { [vim.uri_from_bufnr(ctx.buf)] = edits } },
      }
    end
  end

  return out
end

M.commands = {
  ['java-tools.aop.goto'] = function(args)
    vim.schedule(function()
      require('java-tools.tools.spring.aop.navigate').pick(args[1] or {}, 'Advised by')
    end)
  end,
}

return M
