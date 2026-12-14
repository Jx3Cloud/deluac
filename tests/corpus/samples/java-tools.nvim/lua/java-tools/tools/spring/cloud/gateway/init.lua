---@mod java-tools.tools.spring.cloud.gateway Spring Cloud Gateway routes in config
---
---@brief [[
---Completion, hover and checks for the routes of a gateway in application.yml or
---application.properties:
---
---  uri         `lb://orders` from the services of the workspace, or their local URL
---  predicates  Path=, Method=, Header=, Host=, ... with their arguments, and Path=
---              values from the target service's endpoints
---  filters     StripPrefix=, RewritePath=, CircuitBreaker=, RequestRateLimiter, ...
---
---A route to an unknown `lb://` service, and a Path= that reaches no endpoint of its
---service once StripPrefix is applied, get an info diagnostic. Routes that rewrite
---the path aren't checked.
---
---Also completes `spring.config.import` values (Config Server, optional files).
---@brief ]]

local catalog = require('java-tools.tools.spring.cloud.gateway.catalog')
local endpoints = require('java-tools.tools.spring.cloud.endpoints')
local lsputil = require('java-tools.java.lsputil')
local routes = require('java-tools.tools.spring.cloud.gateway.routes')
local yaml = require('java-tools.tools.spring.cloud.yaml')

local M = {}

local KIND = vim.lsp.protocol.CompletionItemKind

---@param ctx java-tools.server.Ctx
---@return java-tools.cloud.RouteField|nil, java-tools.cloud.ConfigLine|nil, java-tools.cloud.ConfigLine[]
local function field_at(ctx)
  local lines = yaml.walk(ctx)
  local l = yaml.at(lines, ctx.row)

  return l and routes.route_field(l.key), l, lines
end

---The route a field belongs to.
---@param lines java-tools.cloud.ConfigLine[]
---@param key string
---@return java-tools.cloud.Route|nil
local function route_of(lines, key)
  for _, r in ipairs(routes.routes(lines)) do
    if r.key == key then
      return r
    end
  end
end

---Range from `col` to the cursor on the cursor line.
---@param ctx java-tools.server.Ctx
---@param col integer
---@return lsp.Range
local function to_cursor(ctx, col)
  return {
    start = lsputil.pos(ctx.lines, ctx.row, col),
    ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col),
  }
end

---Column where the value being typed starts: after `: `, `- ` or `=`.
---@param ctx java-tools.server.Ctx
---@param l java-tools.cloud.ConfigLine|nil
---@return integer
local function value_start(ctx, l)
  if l and l.value_col <= ctx.col then
    return l.value_col
  end

  local before = ctx.before
  local s = before:match('^.*[:=]%s*()') or before:match('^%s*%-%s*()') or (#before + 1)

  return s - 1
end

---@param ws java-tools.cloud.Workspace
---@param range lsp.Range
---@return lsp.CompletionItem[]
local function uri_items(ws, range)
  local out = {}

  for _, svc in ipairs(ws.services) do
    local where = vim.fn.fnamemodify(svc.dir, ':~:.')

    table.insert(
      out,
      lsputil.item({
        label = 'lb://' .. svc.name,
        kind = KIND.Reference,
        detail = 'service, port ' .. svc.port,
        doc = ('Load balanced through discovery to **%s** (`%s`).'):format(svc.name, where),
        sort = '0' .. svc.name,
      }, range)
    )

    table.insert(
      out,
      lsputil.item({
        label = 'http://localhost:' .. svc.port,
        kind = KIND.Reference,
        detail = svc.name,
        sort = '1' .. svc.name,
      }, range)
    )
  end

  return out
end

---@param specs table<string, { args: string, doc: string }>
---@param range lsp.Range
---@param kind integer
---@return lsp.CompletionItem[]
local function spec_items(specs, range, kind)
  local out = {}

  for name, spec in pairs(specs) do
    local eq = spec.args:find('=', 1, true)
    local insert = eq and (name .. '=${1:' .. spec.args:sub(eq + 1):gsub('[$}\\]', '\\%0') .. '}') or name

    table.insert(
      out,
      lsputil.item({
        label = name,
        kind = kind,
        detail = spec.args,
        doc = spec.doc,
        insert = insert,
        snippet = true,
        filter = name,
      }, range)
    )
  end

  return out
end

---Path= values from the endpoints of the route's service.
---@param ws java-tools.cloud.Workspace
---@param route java-tools.cloud.Route|nil
---@param range lsp.Range
---@return lsp.CompletionItem[]
local function path_items(ws, route, range)
  local ws_mod = require('java-tools.tools.spring.cloud.workspace')
  local svc = route and route.uri and ws_mod.find(ws, route.uri)
  local out, seen = {}, {}

  for _, s in ipairs(svc and { svc } or ws.services) do
    for _, ep in ipairs(endpoints.of(s)) do
      local first = ep.path:match('^(/[^/{]+)')
      local candidates = { (ep.path:gsub('{[^}]+}', '*')) }

      if first then
        table.insert(candidates, 1, first .. '/**')
      end

      for _, p in ipairs(candidates) do
        if not seen[p] then
          seen[p] = true
          table.insert(
            out,
            lsputil.item({
              label = 'Path=' .. p,
              kind = KIND.Value,
              detail = s.name,
              doc = ('`%s %s` in %s'):format(ep.verb, ep.path, s.name),
            }, range)
          )
        end
      end
    end
  end

  return out
end

---Completion in config files.
---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@return lsp.CompletionItem[]|nil
function M.completion(ctx, ws)
  local f, l, lines = field_at(ctx)

  if l and l.key == 'spring.config.import' or ctx.before:match('spring%.config%.import%s*[=:]%s*[^%s]*$') then
    local range = to_cursor(ctx, value_start(ctx, l))

    return vim.tbl_map(function(e)
      return lsputil.item({ label = e[1], kind = KIND.Value, detail = e[2] }, range)
    end, catalog.CONFIG_IMPORTS)
  end

  -- A `- ` item still empty has no config line yet, so its parent tells.
  if not f then
    local above = ctx.before:match('^%s*%-%s*%S*$') and yaml.at(lines, ctx.row - 1)
    local parent = above and routes.route_field(above.key)

    if parent and (parent.field == 'predicates' or parent.field == 'filters') then
      f = parent
    elseif above and (above.key:match('%.predicates$') or above.key:match('%.filters$')) then
      f = routes.route_field(above.key .. '[0]')
    end
  end

  -- `uri: lb://` works anywhere a value is a URL, so it is offered for any `lb://`.
  if not f then
    local typed = ctx.before:match('(lb://[%w%-_.]*)$')

    if typed then
      return uri_items(ws, to_cursor(ctx, ctx.col - #typed))
    end

    return nil
  end

  local range = to_cursor(ctx, value_start(ctx, l))

  if f.field == 'uri' then
    return uri_items(ws, range)
  end

  if f.field == 'predicates' and not f.sub then
    if ctx.before:match('Path=[^,]*$') then
      local s = ctx.before:match('^.*()Path=')

      return path_items(ws, route_of(lines, f.route), to_cursor(ctx, s - 1))
    end

    return spec_items(catalog.PREDICATES, range, KIND.Function)
  end

  if f.field == 'filters' and not f.sub then
    local cb = ctx.before:match('CircuitBreaker=([%w%-_]*)$')

    if cb then
      local svc = require('java-tools.tools.spring.cloud.workspace').service_of(ws, ctx.path)
      local names = svc and require('java-tools.tools.spring.cloud.resilience').configured(svc).circuitbreaker or {}
      local r = to_cursor(ctx, ctx.col - #cb)

      return vim.tbl_map(function(name)
        return lsputil.item({ label = name, kind = KIND.Value, detail = 'resilience4j circuit breaker' }, r)
      end, vim.tbl_keys(names))
    end

    return spec_items(catalog.FILTERS, range, KIND.Function)
  end

  if (f.field == 'predicates' or f.field == 'filters') and f.sub == 'name' then
    return spec_items(f.field == 'predicates' and catalog.PREDICATES or catalog.FILTERS, range, KIND.Function)
  end
end

---Hover in config files.
---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@return string|nil
function M.hover(ctx, ws)
  local f, l = field_at(ctx)

  if not f or not l or not l.value then
    return nil
  end

  if f.field == 'uri' then
    local svc = require('java-tools.tools.spring.cloud.workspace').find(ws, l.value)

    if not svc then
      return nil
    end

    local eps = endpoints.of(svc)

    return ('**%s** on port %d, %d endpoints\n\n`%s`'):format(
      svc.name,
      svc.port,
      #eps,
      vim.fn.fnamemodify(svc.dir, ':~')
    )
  end

  if f.field == 'predicates' or f.field == 'filters' then
    local name = l.value:match('^(%w+)')
    local spec = name and (f.field == 'predicates' and catalog.PREDICATES or catalog.FILTERS)[name]

    if spec then
      return ('**%s** %s\n\n%s\n\n```yaml\n- %s\n```'):format(name, f.field:sub(1, -2), spec.doc, spec.args)
    end
  end
end

---Checks of the routes in a config file.
---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@return lsp.Diagnostic[]
function M.diagnostics(ctx, ws)
  local ws_mod = require('java-tools.tools.spring.cloud.workspace')
  local index = require('java-tools.java.index')
  local list = {}

  for _, r in ipairs(routes.routes(yaml.walk(ctx))) do
    local lb = r.uri and r.uri:match('^lb://([%w%-_.]+)')

    if lb then
      local svc = ws_mod.find(ws, lb)

      if not svc then
        table.insert(list, {
          row = r.uri_row,
          col = r.uri_col,
          end_col = r.uri_col + #r.uri,
          severity = vim.diagnostic.severity.INFO,
          message = ('No service named %s in this workspace'):format(lb),
        })
      elseif index.is_built(svc.root) then
        local paths = routes.forwarded_paths(r)
        local eps = endpoints.of(svc)

        for _, p in ipairs(paths or {}) do
          local hit = vim.iter(eps):any(function(ep)
            return endpoints.path_matches(p, ep.path)
          end)

          if not hit and #eps > 0 then
            local pred = vim.iter(r.predicates):find(function(x)
              return x.value:match('^Path=')
            end)

            table.insert(list, {
              row = pred.row,
              col = pred.col,
              end_col = pred.col + #pred.value,
              severity = vim.diagnostic.severity.INFO,
              message = ('%s forwards %s, which no endpoint of %s serves'):format(r.id or 'Route', p, svc.name),
            })
          end
        end
      end
    end
  end

  return lsputil.diagnostics(ctx.lines, list, 'java-tools')
end

---Definition of a route's uri: the target service's application class.
---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@return lsp.Location[]|nil
function M.definition(ctx, ws)
  local f, l = field_at(ctx)

  if not (f and l and f.field == 'uri' and l.value) then
    return nil
  end

  local ws_mod = require('java-tools.tools.spring.cloud.workspace')
  local svc = ws_mod.find(ws, l.value)

  return svc and ws_mod.main_location(svc)
end

return M
