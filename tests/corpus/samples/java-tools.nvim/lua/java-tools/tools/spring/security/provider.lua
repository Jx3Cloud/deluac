---@mod java-tools.tools.spring.security.provider security language features
---
---@brief [[
---Method security expressions go through the shared SpEL engine of the spring tool
---with the security context. Request matcher paths, the checks of the security
---configuration and method security annotations are this tool's own.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local scanner = require('java-tools.java.scanner')

local M = {}

local spel = require('java-tools.tools.spring.spel').provider { require('java-tools.tools.spring.security.context') }

---@param ctx java-tools.server.Ctx
local function uses_security(ctx)
  return ctx.filetype == 'java' and require('java-tools.core.project').get(ctx.root).uses.security == true
end

local cache = require('java-tools.core.server').track {} ---@type table<integer, { key: string, value: table[] }>

---Problems of the buffer's configuration and annotations, with LSP ranges and edits.
---@param ctx java-tools.server.Ctx
---@return { range: lsp.Range, severity: integer, message: string, code: string, tags?: integer[], fix?: table }[]
local function problems(ctx)
  local idx = require('java-tools.java.index')
  local key = vim.b[ctx.buf].changedtick .. ':' .. idx.get(ctx.root).generation
  local hit = cache[ctx.buf]

  if hit and hit.key == key then
    return hit.value
  end

  local toks, starts = ctx.tokens, ctx.starts
  local security = require('java-tools.core.project').get(ctx.root).versions.security_version
  local found = require('java-tools.tools.spring.security.api').check(ctx.text, toks, security)
  vim.list_extend(
    found,
    require('java-tools.tools.spring.security.inspect').rules(ctx.text, toks, ctx.root, idx.model(ctx.root))
  )
  vim.list_extend(found, require('java-tools.tools.spring.security.method').check(toks, ctx.root))

  -- Edits may be in other files, like a new @EnableMethodSecurity on the configuration.
  local files = { [ctx.path] = { starts = starts, lines = ctx.lines } }

  local function file(path)
    if not files[path] then
      local text = require('java-tools.core.util').file_text(path) or ''
      files[path] = { starts = scanner.line_starts(text), lines = vim.split(text, '\n') }
    end

    return files[path]
  end

  local out = {}

  for _, p in ipairs(found) do
    local fix

    if p.fix then
      local changes = {}

      for _, edit in ipairs(p.fix.edits) do
        local path = edit.path or ctx.path
        local f = file(path)
        local uri = vim.uri_from_fname(path)
        changes[uri] = changes[uri] or {}
        table.insert(changes[uri], { range = lsputil.range(f.starts, f.lines, edit.s, edit.e), newText = edit.text })
      end

      fix = { title = p.fix.title, edit = { changes = changes } }
    end

    out[#out + 1] = {
      range = lsputil.range(starts, ctx.lines, p.s, p.e + 1),
      severity = p.severity,
      message = p.message,
      code = p.code,
      tags = p.tags,
      fix = fix,
    }
  end

  cache[ctx.buf] = { key = key, value = out }

  return out
end

---@param ctx java-tools.server.Ctx
function M.completion(ctx)
  if not uses_security(ctx) then
    return nil
  end

  return require('java-tools.tools.spring.security.matchers').complete(ctx) or spel.completion(ctx)
end

---@param ctx java-tools.server.Ctx
function M.hover(ctx)
  return uses_security(ctx) and spel.hover(ctx) or nil
end

---@param ctx java-tools.server.Ctx
function M.diagnostics(ctx)
  if not uses_security(ctx) then
    return nil
  end

  local out = spel.diagnostics(ctx) or {}

  for _, p in ipairs(problems(ctx)) do
    out[#out + 1] =
      { range = p.range, severity = p.severity, message = p.message, code = p.code, tags = p.tags, source = 'security' }
  end

  return out
end

---@param ctx java-tools.server.Ctx
---@param range lsp.Range
function M.code_actions(ctx, range)
  if not uses_security(ctx) then
    return nil
  end

  local out = spel.code_actions(ctx, range) or {}

  for _, p in ipairs(problems(ctx)) do
    if p.fix and lsputil.overlaps(p.range, range) then
      out[#out + 1] = {
        title = p.fix.title,
        kind = 'quickfix',
        isPreferred = true,
        diagnostics = {
          { range = p.range, severity = p.severity, message = p.message, code = p.code, source = 'security' },
        },
        edit = p.fix.edit,
      }
    end
  end

  return out
end

return M
