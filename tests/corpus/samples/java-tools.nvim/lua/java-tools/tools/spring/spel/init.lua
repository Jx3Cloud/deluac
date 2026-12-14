---@mod java-tools.tools.spring.spel Spring Expression Language
---
---@brief [[
---Completion, hover and checks for SpEL in Java strings, wherever Spring evaluates it.
---The engine is shared, and each context says where its expressions are and what they
---can use:
---
---  cache   key, condition and unless of @Cacheable, @CachePut, @CacheEvict
---  events  condition of @EventListener and @TransactionalEventListener
---  value   @Value("#{...}") and @ConditionalOnExpression
---  data    :#{...} and ?#{...} in Spring Data @Query
---
---Other tools bring their own contexts through `M.provider`, like the security tool for
---@PreAuthorize. The grammar follows
---https://docs.spring.io/spring-framework/reference/core/expressions/language-ref.html
---@brief ]]

local M = {}

local BUILTIN = { 'cache', 'events', 'value', 'data' }

local builtin ---@type java-tools.spel.Context[]|nil

---The contexts this module ships.
---@return java-tools.spel.Context[]
function M.contexts()
  if not builtin then
    builtin = {}

    for _, name in ipairs(BUILTIN) do
      table.insert(builtin, require('java-tools.tools.spring.spel.contexts.' .. name))
    end
  end

  return builtin
end

---The contexts that apply to the project of a buffer. Cheap enough for every request.
---@param ctx java-tools.server.Ctx
---@param contexts java-tools.spel.Context[]
---@return java-tools.spel.Context[]
local function active(ctx, contexts)
  if ctx.filetype ~= 'java' then
    return {}
  end

  local project = require('java-tools.core.project').get(ctx.root)

  return vim.tbl_filter(function(c)
    return c.applies(project)
  end, contexts)
end

---The sites of a buffer, each knowing its project root.
local function sites_of(ctx, contexts)
  local list, starts = require('java-tools.tools.spring.spel.sites').of_buffer(ctx.buf, contexts)

  for _, site in ipairs(list) do
    site.root = ctx.root
  end

  return list, starts
end

---Server provider functions for a set of contexts, in the shape of
---|java-tools.ServerProvider|: completion, hover, diagnostics and code actions.
---@param contexts java-tools.spel.Context[]|fun(): java-tools.spel.Context[]
---@return { completion: function, hover: function, diagnostics: function, code_actions: function }
function M.provider(contexts)
  local lsputil = require('java-tools.java.lsputil')
  local literals = require('java-tools.java.literals')

  local function resolve()
    return type(contexts) == 'function' and contexts() or contexts
  end

  local function model(ctx)
    return require('java-tools.java.index').model(ctx.root)
  end

  ---The site under the cursor, with what it takes to answer about it.
  local function cursor(ctx)
    local list = active(ctx, resolve())

    if #list == 0 then
      return nil
    end

    local sites, starts = sites_of(ctx, list)
    local pos = lsputil.cursor_offset(ctx, starts)
    local site, off, seg = require('java-tools.tools.spring.spel.sites').at(sites, pos)

    return site, off, seg, starts, pos
  end

  local provider = {}

  function provider.completion(ctx)
    if not lsputil.maybe_in_string(ctx) then
      return nil
    end

    local site, off, seg, starts, pos = cursor(ctx)

    if not site then
      return nil
    end

    local items, word_start =
      require('java-tools.tools.spring.spel.complete').complete(site, off, seg, model(ctx), ctx.root)
    local range = lsputil.range(starts, ctx.lines, literals.to_buffer(site.strings, word_start), pos)
    local out = {}

    for i, it in ipairs(items) do
      it.sort = ('%04d'):format(i)
      out[#out + 1] = lsputil.item(it, range)
    end

    return out
  end

  function provider.hover(ctx)
    local site, off, seg = cursor(ctx)

    if not site then
      return nil
    end

    return require('java-tools.tools.spring.spel.complete').hover(site, off, seg, model(ctx))
  end

  ---Problems of the buffer, with buffer ranges, and an edit for those that have a fix.
  local function problems(ctx)
    local list = active(ctx, resolve())

    if #list == 0 then
      return {}
    end

    local sites, starts = sites_of(ctx, list)
    local check = require('java-tools.tools.spring.spel.check')
    local m = model(ctx)
    local out = {}

    local function range(site, s, e)
      local bs = literals.to_buffer(site.strings, math.max(s, 1))
      local be = literals.to_buffer(site.strings, e + 1)
      return lsputil.range(starts, ctx.lines, bs, math.max(be, bs + 1))
    end

    for _, site in ipairs(sites) do
      for _, p in ipairs(check.site(site, m)) do
        local fix = p.fix
          and {
            title = p.fix.title,
            edit = { range = range(site, p.fix.s, p.fix.e), newText = p.fix.text },
          }

        out[#out + 1] = {
          range = range(site, p.s, p.e),
          severity = p.severity,
          message = p.message,
          source = site.context.source or 'spel',
          fix = fix,
        }
      end
    end

    return out
  end

  function provider.diagnostics(ctx)
    local out = {}

    for _, p in ipairs(problems(ctx)) do
      out[#out + 1] = { range = p.range, severity = p.severity, message = p.message, source = p.source }
    end

    return #out > 0 and out or nil
  end

  function provider.code_actions(ctx, range)
    local uri = vim.uri_from_fname(ctx.path)
    local out = {}

    for _, p in ipairs(problems(ctx)) do
      if p.fix and lsputil.overlaps(p.range, range) then
        out[#out + 1] = {
          title = p.fix.title,
          kind = 'quickfix',
          isPreferred = true,
          diagnostics = { { range = p.range, severity = p.severity, message = p.message, source = p.source } },
          edit = { changes = { [uri] = { p.fix.edit } } },
        }
      end
    end

    return out
  end

  return provider
end

local builtin_provider

local function get()
  builtin_provider = builtin_provider or M.provider(M.contexts)
  return builtin_provider
end

---Completion for the built-in contexts. Shaped like a server provider's `completion`.
---@param ctx java-tools.server.Ctx
function M.completion(ctx)
  return get().completion(ctx)
end

---Hover for the built-in contexts.
---@param ctx java-tools.server.Ctx
function M.hover(ctx)
  return get().hover(ctx)
end

---Diagnostics for the built-in contexts.
---@param ctx java-tools.server.Ctx
function M.diagnostics(ctx)
  return get().diagnostics(ctx)
end

---Quick fixes for the built-in contexts. Shaped like a server provider's `code_actions`.
---@param ctx java-tools.server.Ctx
---@param range lsp.Range
function M.code_actions(ctx, range)
  return get().code_actions(ctx, range)
end

return M
