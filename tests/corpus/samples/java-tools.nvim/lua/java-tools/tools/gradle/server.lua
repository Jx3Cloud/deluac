---@mod java-tools.tools.gradle.server editor features of Gradle build files
---
---@brief [[
---What the shared build file server (see |java-tools.tools.maven|) answers in a
---Gradle build, by kind of file:
---
---  build.gradle(.kts)    completion, hints on outdated versions with an upgrade
---                        action, catalog accessor hover, definition and diagnostics
---  version catalogs      completion and the same version hints
---  settings.gradle(.kts) completion of `include`
---
---The Maven tool owns the server and calls in here for Gradle files, so each tool
---keeps the logic of its own build.
---@brief ]]

local M = {}

---@param ctx java-tools.server.Ctx
---@return 'script'|'settings'|'catalog'|nil
function M.kind(ctx)
  local base = vim.fs.basename(ctx.path)

  if base:match('^settings%.gradle') then
    return 'settings'
  elseif base:match('^build%.gradle') or base:match('%.gradle%.kts$') then
    return 'script'
  elseif require('java-tools.tools.gradle.toml').is_catalog(ctx.root, ctx.path) then
    return 'catalog'
  end
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  local kind = M.kind(ctx)
  local complete = require('java-tools.tools.gradle.complete')

  if kind == 'script' then
    return complete.script(ctx)
  elseif kind == 'catalog' then
    return complete.catalog(ctx)
  elseif kind == 'settings' then
    return complete.settings(ctx)
  end
end

---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]
function M.diagnostics(ctx)
  local kind = M.kind(ctx)
  local out = {}

  if kind == 'script' or kind == 'catalog' then
    vim.list_extend(out, require('java-tools.tools.gradle.hints').diagnostics(ctx))
  end

  if kind == 'script' then
    vim.list_extend(out, require('java-tools.tools.gradle.catalog').diagnostics(ctx))
  end

  return out
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  return M.kind(ctx) == 'script' and require('java-tools.tools.gradle.catalog').hover(ctx) or nil
end

---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  return M.kind(ctx) == 'script' and require('java-tools.tools.gradle.catalog').definition(ctx) or nil
end

---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]
function M.code_actions(ctx, range)
  local kind = M.kind(ctx)

  if kind == 'script' or kind == 'catalog' then
    return require('java-tools.tools.gradle.hints').actions(ctx, range)
  end

  return {}
end

return M
