---@mod java-tools.tools.spring.cloud.code.completion Cloud code completion
---
---@brief [[
---Completes service names, resilience instance names, endpoint paths of the called
---service and topic names.
---@brief ]]

local endpoints = require('java-tools.tools.spring.cloud.endpoints')
local lsputil = require('java-tools.java.lsputil')
local messaging = require('java-tools.tools.spring.cloud.messaging')
local resilience = require('java-tools.tools.spring.cloud.resilience')
local strings = require('java-tools.tools.spring.cloud.strings')
local workspace = require('java-tools.tools.spring.cloud.workspace')
local cursor = require('java-tools.tools.spring.cloud.code.cursor')

local M = {}

local KIND = vim.lsp.protocol.CompletionItemKind

---@param prefix string
---@return lsp.CompletionItem[]
local function service_items(ws, range, prefix)
  return vim.tbl_map(function(svc)
    return lsputil.item({
      label = prefix .. svc.name,
      kind = KIND.Module,
      detail = 'service, port ' .. svc.port,
    }, range)
  end, ws.services)
end

---@param ctx java-tools.server.Ctx
---@param ws java-tools.cloud.Workspace
---@param svc java-tools.cloud.Service
---@return lsp.CompletionItem[]|nil
function M.completion(ctx, ws, svc)
  local a = strings.annotation_at(ctx)

  if a then
    local range = strings.content_range(ctx, a.token)
    local name = a.ann.name

    if name == 'FeignClient' and (a.key == 'name' or a.key == 'value') then
      return service_items(ws, range, '')
    end

    if resilience.MODULES[name] and a.key == 'name' then
      local names = resilience.configured(svc)[resilience.MODULES[name]] or {}

      return vim.tbl_map(function(n)
        return lsputil.item(
          { label = n, kind = KIND.Value, detail = 'resilience4j ' .. resilience.MODULES[name] },
          range
        )
      end, vim.tbl_keys(names))
    end

    if cursor.MAPPINGS[name] and a.method then
      local c = cursor.client_at(ctx, svc)
      local target = c and workspace.find(ws, c.target_ref)

      if target then
        local base = (c.base or ''):gsub('/+$', '')
        local items = {}

        for _, ep in ipairs(endpoints.of(target)) do
          local p = ep.path

          if base ~= '' and vim.startswith(p, base) then
            p = p:sub(#base + 1)
          end

          -- The endpoint at the client's base path itself is an empty string, already typed.
          if p ~= '' then
            table.insert(
              items,
              lsputil.item({
                label = p,
                kind = KIND.Reference,
                detail = ep.verb .. ' ' .. target.name,
                doc = cursor.endpoint_label(ep),
              }, range)
            )
          end
        end

        return items
      end
    end
  end

  local msg = messaging.at(ctx)

  if msg then
    local range = strings.content_range(ctx, msg.token)

    return vim.tbl_map(function(topic)
      return lsputil.item({ label = topic, kind = KIND.Event, detail = 'topic' }, range)
    end, vim.tbl_keys(messaging.topics(ws)))
  end

  local typed = ctx.before:match('"(lb://[%w%-_.]*)$') or ctx.before:match('"(https?://[%w%-_.]*)$')

  if typed then
    local scheme = typed:match('^(%a+://)')
    local range = {
      start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #typed),
      ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col),
    }

    return service_items(ws, range, scheme)
  end
end

return M
