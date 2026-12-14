---@mod java-tools.tools.spring.cloud.code.diagnostics Cloud code diagnostics
---
---@brief [[
---Warns about client methods no endpoint serves, resilience instances without config,
---and topics nothing sends to.
---@brief ]]

local clients = require('java-tools.tools.spring.cloud.clients')
local endpoints = require('java-tools.tools.spring.cloud.endpoints')
local lsputil = require('java-tools.java.lsputil')
local messaging = require('java-tools.tools.spring.cloud.messaging')
local resilience = require('java-tools.tools.spring.cloud.resilience')
local cursor = require('java-tools.tools.spring.cloud.code.cursor')

local M = {}

---The mapping annotation of a client method, for where to put its diagnostic.
---@param m java-tools.java.Method
---@return java-tools.java.Annotation|nil
local function mapping_annotation(m)
  for _, a in ipairs(m.annotations) do
    if cursor.MAPPINGS[a.name] then
      return a
    end
  end
end

---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@param svc java-tools.cloud.Service
---@return lsp.Diagnostic[]
function M.diagnostics(ctx, ws, svc)
  local list = {}
  local INFO, WARN = vim.diagnostic.severity.INFO, vim.diagnostic.severity.WARN

  local function add(row, col, severity, message)
    local line = ctx.lines[row + 1] or ''
    table.insert(list, { row = row, col = col, end_col = #line, severity = severity, message = message })
  end

  for _, c in ipairs(clients.of(svc)) do
    if c.path_file == ctx.path then
      local hits, target = clients.targets(ws, c)

      if target and #hits == 0 and #endpoints.of(target) > 0 then
        local a = mapping_annotation(c.method)

        add(
          a and a.row or c.method.row,
          a and a.col or c.method.col,
          WARN,
          ('No endpoint of %s serves %s %s'):format(target.name, c.verb, c.path)
        )
      end
    end
  end

  local configured = resilience.configured(svc)

  for _, use in ipairs(resilience.used(svc)) do
    if use.path == ctx.path and not (configured[use.module] or {})[use.name] then
      add(
        use.row,
        use.col,
        INFO,
        ('No resilience4j.%s.instances.%s config, so it runs on the defaults'):format(use.module, use.name)
      )
    end
  end

  local topics = messaging.topics(ws)

  for topic, entry in pairs(topics) do
    if #entry.producers == 0 and not topic:find('${', 1, true) then
      for _, msg in ipairs(entry.consumers) do
        if msg.path == ctx.path then
          add(msg.row, msg.col, INFO, ('Nothing in the workspace sends to %s'):format(topic))
        end
      end
    end
  end

  return lsputil.diagnostics(ctx.lines, list, 'java-tools')
end

return M
