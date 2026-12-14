---@mod java-tools.tools.spring.cloud.provider the cloud tool's server provider
---
---@brief [[
---Sends each request to the part that knows the file: Java code to
---|java-tools.tools.spring.cloud.code|, application config to the gateway routes and
---|java-tools.tools.spring.cloud.config|. Files outside a workspace of services get nothing,
---before anything is read.
---@brief ]]

local M = {}

M.filetypes = { 'java', 'yaml', 'jproperties' }

---Whether a config file is a Spring application config.
---@param path string
---@return boolean
local function is_app_config(path)
  local name = vim.fs.basename(path)

  return name:match('^application') ~= nil or name:match('^bootstrap') ~= nil
end

---The workspace and service of the file, or nil when it is not in one.
---@param ctx java-tools.server.Ctx
---@return java-tools.cloud.Workspace|nil, java-tools.cloud.Service|nil
local function where(ctx)
  if not ctx.root or ctx.path == '' then
    return nil
  end

  if ctx.filetype ~= 'java' and not is_app_config(ctx.path) then
    return nil
  end

  if not require('java-tools.tools.spring.cloud').wanted(ctx.root) then
    return nil
  end

  local workspace = require('java-tools.tools.spring.cloud.workspace')
  local ws = workspace.get(ctx.root)
  local svc = workspace.service_of(ws, ctx.path)

  if not svc then
    return nil
  end

  return ws, svc
end

---Calls `field` on the Java part, or on the config parts in order, first answer wins.
---@param field string
---@param ctx java-tools.server.Ctx
---@return any
local function dispatch(field, ctx)
  local ws, svc = where(ctx)

  if not ws then
    return nil
  end

  if ctx.filetype == 'java' then
    return require('java-tools.tools.spring.cloud.code')[field](ctx, ws, svc)
  end

  local gateway = require('java-tools.tools.spring.cloud.gateway')
  local config = require('java-tools.tools.spring.cloud.config')

  if field == 'completion' then
    return config.completion(ctx, svc) or gateway.completion(ctx, ws)
  elseif field == 'diagnostics' then
    return vim.list_extend(gateway.diagnostics(ctx, ws), config.diagnostics(ctx, svc))
  elseif gateway[field] then
    return gateway[field](ctx, ws)
  end
end

function M.completion(ctx)
  return dispatch('completion', ctx)
end

function M.hover(ctx)
  return dispatch('hover', ctx)
end

function M.definition(ctx)
  return dispatch('definition', ctx)
end

function M.references(ctx)
  if ctx.filetype == 'java' then
    return dispatch('references', ctx)
  end
end

function M.diagnostics(ctx)
  return dispatch('diagnostics', ctx)
end

return M
