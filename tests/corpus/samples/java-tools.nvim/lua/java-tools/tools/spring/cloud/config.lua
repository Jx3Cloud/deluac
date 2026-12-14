---@mod java-tools.tools.spring.cloud.config Spring Cloud keys tied to code
---
---@brief [[
---The parts of a service's config that name things in its code, which the Spring Boot
---language server can't know:
---
---  spring.cloud.stream.bindings.<fn>-in-0   binding names from Function, Consumer
---                                           and Supplier beans
---  spring.cloud.function.definition         those beans, separated by `;`
---  resilience4j.<module>.instances.<name>   flagged when no annotation uses it
---
---Plain property keys stay with the Spring Boot server.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local resilience = require('java-tools.tools.spring.cloud.resilience')
local yaml = require('java-tools.tools.spring.cloud.yaml')

local M = {}

local KIND = vim.lsp.protocol.CompletionItemKind

local ANNOTATION = {} ---@type table<string, string> config module -> annotation

for ann, module in pairs(resilience.MODULES) do
  ANNOTATION[module] = ann
end

local FUNCTIONAL = {
  Function = { 'in', 'out' },
  Consumer = { 'in' },
  Supplier = { 'out' },
  BiFunction = { 'in', 'out' },
}

---Function, Consumer and Supplier beans of a service.
---@param svc java-tools.cloud.Service
---@return java-tools.index.Bean[]
function M.functions(svc)
  local index = require('java-tools.java.index')

  if not index.is_built(svc.root) then
    return {}
  end

  return vim.tbl_filter(function(b)
    return FUNCTIONAL[b.type] ~= nil and vim.startswith(b.path, svc.dir .. '/')
  end, index.model(svc.root).beans)
end

---The key a new YAML line at the cursor would get a child of: the nearest line above
---with less indent.
---@param ctx java-tools.server.Ctx
---@param walked java-tools.cloud.ConfigLine[]
---@return string|nil
local function yaml_parent(ctx, walked)
  local indent = #ctx.line:match('^(%s*)')

  for row = ctx.row - 1, 0, -1 do
    local raw = ctx.lines[row + 1]

    if raw:match('%S') and not raw:match('^%s*#') and #raw:match('^(%s*)') < indent then
      local l = yaml.at(walked, row)
      return l and l.key
    end
  end
end

---@param ctx java-tools.server.Ctx
---@param svc java-tools.cloud.Service
---@return lsp.CompletionItem[]|nil
function M.completion(ctx, svc)
  local walked = yaml.walk(ctx)
  local l = yaml.at(walked, ctx.row)

  -- Binding names, as a YAML key under `bindings:` or after the dot in properties.
  local typed

  if ctx.filetype == 'yaml' then
    typed = yaml_parent(ctx, walked) == 'spring.cloud.stream.bindings' and ctx.before:match('^%s*([%w%-_]*)$')
  else
    typed = ctx.before:match('^%s*spring%.cloud%.stream%.bindings%.([%w%-_]*)$')
  end

  if typed then
    local range = {
      start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #typed),
      ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col),
    }
    local items = {}

    for _, b in ipairs(M.functions(svc)) do
      for _, dir in ipairs(FUNCTIONAL[b.type]) do
        local name = ('%s-%s-0'):format(b.name, dir)
        table.insert(items, lsputil.item({ label = name, kind = KIND.Field, detail = b.type .. ' bean' }, range))
      end
    end

    return items
  end

  local is_definition = (l and l.key == 'spring.cloud.function.definition')
    or ctx.before:match('spring%.cloud%.function%.definition%s*[=:]')

  if is_definition then
    local word = ctx.before:match('([%w_]*)$')
    local range = {
      start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #word),
      ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col),
    }

    return vim.tbl_map(function(b)
      return lsputil.item({ label = b.name, kind = KIND.Function, detail = b.type .. ' bean' }, range)
    end, M.functions(svc))
  end
end

---Resilience4j instances no annotation of the service uses.
---@param ctx java-tools.server.Ctx
---@param svc java-tools.cloud.Service
---@return lsp.Diagnostic[]
function M.diagnostics(ctx, svc)
  if not require('java-tools.java.index').is_built(svc.root) then
    return {}
  end

  local used = {}

  for _, u in ipairs(resilience.used(svc)) do
    used[u.module .. '.' .. u.name] = true
  end

  local list, seen = {}, {}

  for _, l in ipairs(yaml.walk(ctx)) do
    local module, name = l.key:match('^resilience4j%.([%w%-]+)%.instances%.([^.]+)$')

    if not module then
      module, name = l.key:match('^resilience4j%.([%w%-]+)%.instances%.([^.]+)%.')
    end

    local id = module and (module:gsub('%-', '') .. '.' .. name)

    if id and not used[id] and not seen[id] then
      seen[id] = true
      local col = (ctx.lines[l.row + 1]:find(name, 1, true) or 1) - 1

      table.insert(list, {
        row = l.row,
        col = col,
        end_col = col + #name,
        severity = vim.diagnostic.severity.INFO,
        message = ('No @%s uses the instance %s'):format(ANNOTATION[module:gsub('%-', '')] or module, name),
      })
    end
  end

  return lsputil.diagnostics(ctx.lines, list, 'java-tools')
end

return M
