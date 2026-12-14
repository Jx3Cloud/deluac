---@mod java-tools.tools.spring.cloud.clients HTTP clients of other services
---
---@brief [[
---Finds the declarative HTTP clients in a service and the service each one calls:
---
---  OpenFeign     @FeignClient(name, url, path) with Spring MVC mapping annotations
---  HTTP services @HttpExchange interfaces with @GetExchange, @PostExchange, ...
---
---The target of an @HttpExchange interface comes from its own `url`, from
---@ImportHttpServices(group, types) with the group's base-url property, from a
---`baseUrl("http://orders")` next to `createClient(OrdersClient.class)`, or else
---from its name: `OrdersClient` calls `orders`.
---@brief ]]

local endpoints = require('java-tools.tools.spring.cloud.endpoints')
local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.cloud.ClientMethod
---@field iface java-tools.java.Type
---@field method java-tools.java.Method
---@field verb string
---@field path string Full path, the client's base path included.
---@field base string|nil The client's base path.
---@field target_ref string|nil Service name or URL the client points at.
---@field path_file string
---@field owner java-tools.cloud.Service

local MVC_VERBS = {
  GetMapping = 'GET',
  PostMapping = 'POST',
  PutMapping = 'PUT',
  DeleteMapping = 'DELETE',
  PatchMapping = 'PATCH',
  RequestMapping = 'ANY',
}

local EXCHANGE_VERBS = {
  GetExchange = 'GET',
  PostExchange = 'POST',
  PutExchange = 'PUT',
  DeleteExchange = 'DELETE',
  PatchExchange = 'PATCH',
  HttpExchange = 'ANY',
}

---The verb and path of a client method, from its mapping annotation.
---@param m java-tools.java.Method
---@param verbs table<string, string>
---@return string|nil verb, string|nil path
local function mapping_of(m, verbs)
  for _, a in ipairs(m.annotations) do
    local verb = verbs[a.name]

    if verb then
      if verb == 'ANY' then
        local method = scanner.arg_string(a, 'method') or scanner.arg_text(a, 'method') or ''
        verb = method:match('(%u%u+)') or 'ANY'
      end

      local path = scanner.arg_string(a, 'value') or scanner.arg_string(a, 'path') or scanner.arg_string(a, 'url') or ''

      return verb, path
    end
  end
end

---Where an @HttpExchange interface points, from configuration classes of its service.
---Maps interface simple names to a base URL or group name.
---@param model java-tools.index.Model
---@param svc java-tools.cloud.Service
---@return table<string, string>
local function exchange_bindings(model, svc)
  local out = {}

  for _, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      if vim.startswith(entry.path, svc.dir .. '/') then
        local imp = scanner.find(entry.type.annotations, 'ImportHttpServices')

        if imp then
          local group = scanner.arg_string(imp, 'group') or scanner.arg_string(imp, 'value')
          local types = scanner.arg_text(imp, 'types') or ''
          local base = group
            and (
              svc.props['spring.http.serviceclient.' .. group .. '.base-url']
              or svc.props['spring.http.client.service.group.' .. group .. '.base-url']
            )

          for name in types:gmatch('([%w_]+)%.class') do
            out[name] = base or group
          end
        end
      end
    end
  end

  -- `baseUrl("http://orders")` ... `createClient(OrdersClient.class)` in a configuration class.
  local read = {}

  for _, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      local is_config = scanner.find(entry.type.annotations, 'Configuration') ~= nil

      if is_config and not read[entry.path] and vim.startswith(entry.path, svc.dir .. '/') then
        read[entry.path] = true
        local text = util.file_text(entry.path) or ''

        if text:find('createClient', 1, true) then
          local toks = scanner.tokenize(text)
          local base

          for i, t in ipairs(toks) do
            if t.t == 'ident' and t.v == 'baseUrl' and toks[i + 2] and toks[i + 2].t == 'string' then
              base = toks[i + 2].v
            elseif t.t == 'ident' and t.v == 'createClient' and base and toks[i + 2] and toks[i + 2].t == 'ident' then
              out[toks[i + 2].v] = out[toks[i + 2].v] or base
            end
          end
        end
      end
    end
  end

  return out
end

---The service an interface name suggests: `OrdersClient`, `OrderServiceClient`.
---@param name string
---@return string
local function name_hint(name)
  return (name:gsub('Client$', ''):gsub('Service$', ''):gsub('Api$', ''):gsub('(%l)(%u)', '%1-%2'):lower())
end

local cache = setmetatable({}, { __mode = 'k' }) ---@type table<table, table<string, java-tools.cloud.ClientMethod[]>>

---Client methods declared in a service.
---@param svc java-tools.cloud.Service
---@return java-tools.cloud.ClientMethod[]
function M.of(svc)
  local index = require('java-tools.java.index')

  if not index.is_built(svc.root) then
    index.get(svc.root)
    return {}
  end

  local model = index.model(svc.root)
  cache[model] = cache[model] or {}

  if cache[model][svc.dir] then
    return cache[model][svc.dir]
  end

  local out = {}
  local bindings

  for _, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      local t = entry.type

      if t.kind == 'interface' and vim.startswith(entry.path, svc.dir .. '/') then
        local feign = scanner.find(t.annotations, 'FeignClient')
        local exchange = scanner.find(t.annotations, 'HttpExchange')
        local uses_exchange = exchange ~= nil

        for _, m in ipairs(t.methods) do
          if mapping_of(m, EXCHANGE_VERBS) then
            uses_exchange = true
          end
        end

        if feign or uses_exchange then
          local target, base

          if feign then
            local url = scanner.arg_string(feign, 'url')
            target = (url and url ~= '' and url)
              or scanner.arg_string(feign, 'name')
              or scanner.arg_string(feign, 'value')
              or scanner.arg_string(feign, 'contextId')
            base = scanner.arg_string(feign, 'path')

            -- An absolute url may carry a path of its own.
            if url and url:match('^%a[%w+.-]*://[^/]+/') then
              base = endpoints.join(url:match('^%a[%w+.-]*://[^/]+(/.*)$'), base)
            end

            local class_rm = scanner.find(t.annotations, 'RequestMapping')
            base = endpoints.join(
              base,
              class_rm and (scanner.arg_string(class_rm, 'value') or scanner.arg_string(class_rm, 'path'))
            )
          else
            local value = exchange and (scanner.arg_string(exchange, 'url') or scanner.arg_string(exchange, 'value'))

            if value and value:match('^%a[%w+.-]*://') then
              target = value
              base = value:match('^%a[%w+.-]*://[^/]+(/.*)$')
            else
              base = value
              bindings = bindings or exchange_bindings(model, svc)
              target = bindings[t.name] or name_hint(t.name)
            end
          end

          for _, m in ipairs(t.methods) do
            local verb, path = mapping_of(m, feign and MVC_VERBS or EXCHANGE_VERBS)

            if verb then
              table.insert(out, {
                iface = t,
                method = m,
                verb = verb,
                path = endpoints.join(base, path),
                base = base,
                target_ref = target,
                path_file = entry.path,
                owner = svc,
              })
            end
          end
        end
      end
    end
  end

  cache[model][svc.dir] = out

  return out
end

---Every client method in the workspace.
---@param ws java-tools.cloud.Workspace
---@return java-tools.cloud.ClientMethod[]
function M.all(ws)
  local out = {}

  for _, svc in ipairs(ws.services) do
    vim.list_extend(out, M.of(svc))
  end

  return out
end

---The endpoints a client method reaches, and the service it targets.
---@param ws java-tools.cloud.Workspace
---@param c java-tools.cloud.ClientMethod
---@return java-tools.cloud.Endpoint[] endpoints, java-tools.cloud.Service|nil target
function M.targets(ws, c)
  local target = require('java-tools.tools.spring.cloud.workspace').find(ws, c.target_ref)

  if not target then
    return {}, nil
  end

  return endpoints.matching(target, c.verb, c.path), target
end

return M
