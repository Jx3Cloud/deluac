---@mod java-tools.tools.spring.cloud.code.cursor Java code under the cursor
---
---@brief [[
---Finds what the cursor is on in a Java file of a service: the client method, the
---endpoint it serves, and the service a string names. Also lists the clients that call
---an endpoint.
---@brief ]]

local clients = require('java-tools.tools.spring.cloud.clients')
local endpoints = require('java-tools.tools.spring.cloud.endpoints')
local lsputil = require('java-tools.java.lsputil')
local strings = require('java-tools.tools.spring.cloud.strings')
local workspace = require('java-tools.tools.spring.cloud.workspace')

local M = {}

M.MAPPINGS = {
  GetMapping = true,
  PostMapping = true,
  PutMapping = true,
  DeleteMapping = true,
  PatchMapping = true,
  RequestMapping = true,
  GetExchange = true,
  PostExchange = true,
  PutExchange = true,
  DeleteExchange = true,
  PatchExchange = true,
  HttpExchange = true,
}

---The method whose declaration, annotations included, holds the cursor row.
---@param ctx java-tools.server.Ctx
---@return java-tools.java.Method|nil
local function method_at(ctx)
  local file = require('java-tools.java.index').file(ctx.path)

  for _, t in ipairs(file and file.all_types or {}) do
    for _, m in ipairs(t.methods) do
      local first = m.row

      for _, a in ipairs(m.annotations) do
        first = math.min(first, a.row)
      end

      if ctx.row >= first and ctx.row <= m.row then
        return m
      end
    end
  end
end

---@param a java-tools.java.Method
---@param b java-tools.java.Method
---@return boolean
local function same_method(a, b)
  return a.name == b.name and a.row == b.row
end

---The client method under the cursor.
---@param ctx java-tools.server.Ctx
---@param svc java-tools.cloud.Service
---@return java-tools.cloud.ClientMethod|nil
function M.client_at(ctx, svc)
  local m = method_at(ctx)

  if not m then
    return nil
  end

  for _, c in ipairs(clients.of(svc)) do
    if c.path_file == ctx.path and same_method(c.method, m) then
      return c
    end
  end
end

---The endpoint under the cursor.
---@param ctx java-tools.server.Ctx
---@param svc java-tools.cloud.Service
---@return java-tools.cloud.Endpoint|nil
function M.endpoint_at(ctx, svc)
  local m = method_at(ctx)

  if not m then
    return nil
  end

  for _, ep in ipairs(endpoints.of(svc)) do
    if ep.mapping.path_file == ctx.path and same_method(ep.mapping.method, m) then
      return ep
    end
  end
end

---@param ep java-tools.cloud.Endpoint
---@return lsp.Location
function M.endpoint_location(ep)
  return lsputil.location(ep.mapping.path_file, ep.mapping.method.row, ep.mapping.method.col)
end

---@param ep java-tools.cloud.Endpoint
---@return string
function M.endpoint_label(ep)
  return ('`%s %s` in **%s**, %s.%s'):format(
    ep.verb,
    ep.path,
    ep.service.name,
    ep.mapping.type.name,
    ep.mapping.method.name
  )
end

---Clients anywhere in the workspace that call an endpoint.
---@param ws java-tools.cloud.Workspace
---@param ep java-tools.cloud.Endpoint
---@return java-tools.cloud.ClientMethod[]
function M.callers(ws, ep)
  local out = {}

  for _, c in ipairs(clients.all(ws)) do
    local hits = clients.targets(ws, c)

    for _, hit in ipairs(hits) do
      if hit.mapping == ep.mapping then
        table.insert(out, c)
        break
      end
    end
  end

  return out
end

---The service a string names, when it is a service reference: a @FeignClient name or
---an `lb://` / `http://` URL.
---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@return java-tools.cloud.Service|nil
function M.service_string(ctx, ws)
  local a = strings.annotation_at(ctx)

  if a and a.ann.name == 'FeignClient' and (a.key == 'name' or a.key == 'value' or a.key == 'url') then
    return workspace.find(ws, a.token.v)
  end

  local toks = ctx.tokens
  local offset = strings.offset(ctx)

  for _, t in ipairs(toks) do
    if t.t == 'string' and t.vs and offset >= t.vs and offset <= t.e then
      if t.v:match('^lb://') or t.v:match('^https?://') then
        return workspace.find(ws, t.v)
      end

      return nil
    end
  end
end

---@param ws java-tools.cloud.Workspace
---@param range lsp.Range

return M
