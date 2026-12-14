---@mod java-tools.jdtls.handlers how the client answers jdtls
---
---@brief [[
---The notification and request handlers of the jdtls client, plus the state they feed:
---the status of each server for the status line and the full progress log for
---`:Java progress`.
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

local PROTOBUF = 'java.protobuf.generateSources'

---Status of each jdtls, by root, for the status line.
---@type table<string, string>
M.status = {}

---@param client vim.lsp.Client|nil
---@param text string
function M.set_status(client, text)
  if client and client.root_dir then
    M.status[client.root_dir] = text
    vim.schedule(function()
      vim.cmd.redrawstatus { bang = true }
    end)
  end
end

---Progress jobs jdtls has open, by root and token. A big project goes on building and
---indexing long after the server is ready, and the status says so.
---@type table<string, table<string, boolean>>
M.busy = {}

---How long a job runs before the status turns to `indexing`, and how long no job runs before
---it is `ready` again. A small project's jobs end sooner, so its status never changes.
M.SLOW_MS = 1500
M.QUIET_MS = 2000

---@param client vim.lsp.Client|nil
---@param result { token: string|integer, value: table }
function M.track(client, result)
  local root = client and client.root_dir

  if not root or type(result.value) ~= 'table' then
    return
  end

  local kind, token = result.value.kind, tostring(result.token)
  local jobs = M.busy[root] or {}
  M.busy[root] = jobs

  if kind == 'begin' then
    jobs[token] = true

    vim.defer_fn(function()
      if jobs[token] and M.status[root] == 'ready' then
        M.set_status(client, 'indexing')
      end
    end, M.SLOW_MS)
  elseif kind == 'end' then
    jobs[token] = nil

    vim.defer_fn(function()
      if M.status[root] == 'indexing' and next(jobs) == nil then
        M.set_status(client, 'ready')
      end
    end, M.QUIET_MS)
  end
end

---Full progress messages, newest last, for `:Java progress`.
---@type string[]
M.progress_log = {}

---@param text string
function M.remember(text)
  table.insert(M.progress_log, os.date('%H:%M:%S ') .. text)

  if #M.progress_log > 500 then
    table.remove(M.progress_log, 1)
  end
end

---Replaces URLs and long paths in a message with their last part.
---`https://repo.maven.apache.org/.../json-path-3.0.0.pom` becomes `json-path-3.0.0.pom`.
---@param text string
---@return string
function M.shorten(text)
  text = text:gsub('%a[%w+.-]*://[^%s%)]+', function(url)
    return url:match('([^/]+)/?$') or url
  end)
  text = text:gsub('/[^%s%)]*/([^/%s%)]+)', '%1')

  return text
end

local IMPORT_FAILURES = {
  { 'Could not find artifact (%S+)', 'missing artifact %s' },
  { 'Could not resolve dependencies for project (%S+)', 'dependencies of %s did not resolve' },
  { 'Failed to configure some Maven project', 'some Maven modules failed to configure' },
  {
    'Unsupported class file major version (%d+)',
    'the Gradle version is too old for the JDK running it (class file %s)',
  },
  { 'Could not run build action', 'the Gradle build failed to configure' },
  { 'Could not install Gradle distribution', 'the Gradle wrapper could not be downloaded' },
}

---A short reason when a jdtls log message says the build import failed, else nil.
---@param message string
---@return string|nil
function M.import_failure(message)
  for _, f in ipairs(IMPORT_FAILURES) do
    local found = message:match(f[1])

    if found then
      return (f[2]:format(type(found) == 'string' and found:gsub('%.$', '') or ''))
    end
  end
end

-- Projects whose import failure was already reported, by root.
local reported_import = {}

---@type table<string, lsp.Handler>
M.handlers = {
  -- jdtls keeps registering capabilities while it shuts down. Neovim's own handler asserts the
  -- client still exists, so a late request would raise an error for every registration.
  ['client/registerCapability'] = function(err, params, ctx)
    if not vim.lsp.get_client_by_id(ctx.client_id) then
      return vim.NIL
    end

    return vim.lsp.handlers['client/registerCapability'](err, params, ctx)
  end,

  -- A build that fails to import leaves jdtls quiet, with only a log entry. The
  -- first such failure of a project becomes one short notification.
  ['window/logMessage'] = function(err, result, ctx)
    local reason = result and M.import_failure(result.message or '')
    local client = vim.lsp.get_client_by_id(ctx.client_id)
    local root = client and client.root_dir or ''

    if reason and not reported_import[root] then
      reported_import[root] = true
      util.warn(
        ('jdtls could not import the build of %s: %s. `:Java log` has the details.'):format(
          vim.fs.basename(root),
          reason
        )
      )
    end

    return vim.lsp.handlers['window/logMessage'](err, result, ctx)
  end,

  -- jdtls offers to generate Java for a project's proto files. The default answers with a
  -- prompt, and `jdtls.protobuf = 'generate'` takes the offer without one.
  ['window/showMessageRequest'] = function(err, params, ctx)
    local client = vim.lsp.get_client_by_id(ctx.client_id)

    for _, action in ipairs(params and params.actions or {}) do
      if client and action.command == PROTOBUF and config.jdtls.protobuf == 'generate' then
        client:exec_cmd(action)

        return action
      end
    end

    return vim.lsp.handlers['window/showMessageRequest'](err, params, ctx)
  end,

  ['language/status'] = function(_, result, ctx)
    local client = vim.lsp.get_client_by_id(ctx.client_id)

    if result.type == 'ServiceReady' then
      M.set_status(client, 'ready')
      vim.api.nvim_exec_autocmds('User', { pattern = 'JavaToolsReady', data = { client_id = ctx.client_id } })
    elseif result.type == 'Started' then
      if M.status[client and client.root_dir or ''] ~= 'ready' then
        M.set_status(client, 'ready')
        vim.api.nvim_exec_autocmds('User', { pattern = 'JavaToolsReady', data = { client_id = ctx.client_id } })
      end
    elseif result.type == 'Error' then
      M.set_status(client, 'error')
      util.error('jdtls: ' .. tostring(result.message))
    elseif result.type == 'Starting' then
      M.set_status(client, 'starting')
    end
  end,

  -- jdtls puts whole download URLs and file paths in its progress. fidget and status
  -- lines get the file name only, and `:Java progress` shows the full text.
  ['$/progress'] = function(err, result, ctx)
    local value = result and result.value

    M.track(vim.lsp.get_client_by_id(ctx.client_id), result)

    if type(value) == 'table' then
      for _, field in ipairs { 'title', 'message' } do
        if type(value[field]) == 'string' then
          local full = value[field]
          value[field] = M.shorten(full)

          if field == 'message' and full ~= value[field] then
            M.remember(full)
          end
        end
      end
    end

    return vim.lsp.handlers['$/progress'](err, result, ctx)
  end,

  ['language/actionableNotification'] = function(_, result)
    local cmds = result.commands or {}

    if #cmds == 0 then
      util.notify(result.message, result.severity == 1 and vim.log.levels.ERROR or vim.log.levels.INFO)
      return
    end

    vim.schedule(function()
      vim.ui.select(cmds, {
        prompt = result.message,
        format_item = function(c)
          return c.title
        end,
      }, function(c)
        if c then
          local client = require('java-tools.core.jdtls').client()

          if client then
            client:exec_cmd(c)
          end
        end
      end)
    end)
  end,

  ['language/eventNotification'] = function(_, result)
    vim.api.nvim_exec_autocmds('User', { pattern = 'JavaToolsEvent', data = result })
  end,

  ['workspace/executeClientCommand'] = function(_, params, ctx)
    local client = vim.lsp.get_client_by_id(ctx.client_id)
    local fn = (client and client.commands or {})[params.command] or vim.lsp.commands[params.command]

    -- A request handler answers with `result, err`, so errors go second.
    if not fn then
      return nil,
        vim.lsp.rpc_response_error(
          vim.lsp.protocol.ErrorCodes.MethodNotFound,
          'Command ' .. params.command .. ' not supported on client'
        )
    end

    local ok, result = pcall(fn, params.arguments, ctx)

    if not ok then
      return nil, vim.lsp.rpc_response_error(vim.lsp.protocol.ErrorCodes.InternalError, tostring(result))
    end

    return result == nil and vim.NIL or result
  end,
}

return M
