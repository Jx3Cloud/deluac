---@mod java-tools.tools.spring.cloud.code.navigate Cloud code navigation
---
---@brief [[
---Jumps from a client method to the endpoints it calls, from a topic to its senders
---or listeners, and from an endpoint to the clients that call it.
---@brief ]]

local clients = require('java-tools.tools.spring.cloud.clients')
local lsputil = require('java-tools.java.lsputil')
local messaging = require('java-tools.tools.spring.cloud.messaging')
local resilience = require('java-tools.tools.spring.cloud.resilience')
local strings = require('java-tools.tools.spring.cloud.strings')
local workspace = require('java-tools.tools.spring.cloud.workspace')
local cursor = require('java-tools.tools.spring.cloud.code.cursor')

local M = {}

---@param list java-tools.cloud.Message[]
---@return lsp.Location[]
local function message_locations(list)
  return vim.tbl_map(function(msg)
    return lsputil.location(msg.path, msg.row, msg.col)
  end, list)
end

---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@param svc java-tools.cloud.Service
---@return lsp.Location[]|nil
function M.definition(ctx, ws, svc)
  local msg = messaging.at(ctx)

  if msg then
    local entry = messaging.topics(ws)[msg.topic]

    if entry then
      return message_locations(msg.role == 'producer' and entry.consumers or entry.producers)
    end

    return nil
  end

  local a = strings.annotation_at(ctx)

  if a and resilience.MODULES[a.ann.name] and a.key == 'name' then
    local path, row = resilience.config_row(svc, resilience.MODULES[a.ann.name], a.token.v)

    return path and { lsputil.location(path, row, 0) } or nil
  end

  local target = cursor.service_string(ctx, ws)

  if target then
    return workspace.main_location(target)
  end

  local c = cursor.client_at(ctx, svc)

  if c then
    local hits = clients.targets(ws, c)

    return #hits > 0 and vim.tbl_map(cursor.endpoint_location, hits) or nil
  end
end

---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@param svc java-tools.cloud.Service
---@return lsp.Location[]|nil
function M.references(ctx, ws, svc)
  local msg = messaging.at(ctx)

  if msg then
    local entry = messaging.topics(ws)[msg.topic]

    return entry and message_locations(vim.list_extend(vim.list_slice(entry.producers), entry.consumers)) or nil
  end

  local ep = cursor.endpoint_at(ctx, svc)

  if ep then
    local list = cursor.callers(ws, ep)

    return #list > 0
        and vim.tbl_map(function(c)
          return lsputil.location(c.path_file, c.method.row, c.method.col)
        end, list)
      or nil
  end
end

return M
