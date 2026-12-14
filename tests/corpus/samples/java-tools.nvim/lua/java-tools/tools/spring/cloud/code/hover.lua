---@mod java-tools.tools.spring.cloud.code.hover Cloud code hover
---
---@brief [[
---Shows the endpoint a client method calls, the clients that call an endpoint, the
---producers and consumers of a topic, and what a resilience instance is set to.
---@brief ]]

local clients = require('java-tools.tools.spring.cloud.clients')
local endpoints = require('java-tools.tools.spring.cloud.endpoints')
local messaging = require('java-tools.tools.spring.cloud.messaging')
local resilience = require('java-tools.tools.spring.cloud.resilience')
local strings = require('java-tools.tools.spring.cloud.strings')
local cursor = require('java-tools.tools.spring.cloud.code.cursor')

local M = {}

---Markdown on the producers and consumers of a topic.
---@param topic string
---@param entry { producers: java-tools.cloud.Message[], consumers: java-tools.cloud.Message[] }|nil
---@return string
local function topic_markdown(topic, entry)
  local lines = { ('**topic** `%s`'):format(topic) }

  for _, part in ipairs { { 'Producers', 'producers' }, { 'Consumers', 'consumers' } } do
    local list = entry and entry[part[2]] or {}
    table.insert(lines, '')
    table.insert(lines, ('%s (%d)'):format(part[1], #list))

    for _, msg in ipairs(list) do
      table.insert(lines, ('- %s: %s (%s)'):format(msg.service.name, msg.label, msg.kind))
    end
  end

  return table.concat(lines, '\n')
end

---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@param svc java-tools.cloud.Service
---@return string|nil
function M.hover(ctx, ws, svc)
  local msg = messaging.at(ctx)

  if msg then
    return topic_markdown(msg.topic, messaging.topics(ws)[msg.topic])
  end

  local a = strings.annotation_at(ctx)

  if a and resilience.MODULES[a.ann.name] and a.key == 'name' then
    local module = resilience.MODULES[a.ann.name]
    local settings = (resilience.configured(svc)[module] or {})[a.token.v]

    return resilience.describe(module, a.token.v, settings)
  end

  local target = cursor.service_string(ctx, ws)

  if target then
    return ('**%s** on port %d, %d endpoints\n\n`%s`'):format(
      target.name,
      target.port,
      #endpoints.of(target),
      vim.fn.fnamemodify(target.dir, ':~')
    )
  end

  local c = cursor.client_at(ctx, svc)

  if c then
    local hits, t = clients.targets(ws, c)

    if not t then
      return ('`%s %s` on `%s`, which is not a service of this workspace'):format(c.verb, c.path, c.target_ref or '?')
    end

    if #hits == 0 then
      return ('`%s %s`: no endpoint of **%s** serves it'):format(c.verb, c.path, t.name)
    end

    local lines = { ('`%s %s` calls'):format(c.verb, c.path), '' }

    for _, ep in ipairs(hits) do
      table.insert(lines, '- ' .. cursor.endpoint_label(ep))
    end

    return table.concat(lines, '\n')
  end

  local ep = cursor.endpoint_at(ctx, svc)

  if ep then
    local list = cursor.callers(ws, ep)

    if #list == 0 then
      return nil
    end

    local lines = { ('`%s %s` is called by'):format(ep.verb, ep.path), '' }

    for _, cm in ipairs(list) do
      table.insert(lines, ('- **%s** %s.%s'):format(cm.owner.name, cm.iface.name, cm.method.name))
    end

    return table.concat(lines, '\n')
  end
end

return M
