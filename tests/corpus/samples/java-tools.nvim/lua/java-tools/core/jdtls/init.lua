---@mod java-tools.jdtls the jdtls client
---
---@brief [[
---Registers jdtls with |vim.lsp.config()| as `jdtls` and starts it for Java buffers.
---
---Each project root gets its own jdtls with its own workspace data in
---`jdtls.workspace_dir`. The root is the top of a Maven or Gradle build, so every
---module of a multi-module build shares one server.
---
---Tools add jdtls extension bundles and settings. The Lombok agent loads when
---`jdtls.lombok` is on. The JDKs found by |java-tools.runtimes| become
---`java.configuration.runtimes`, so each project builds with the Java it asks for.
---
---Fields this plugin does not set, like `on_attach`, can come from
---`vim.lsp.config('jdtls', ...)`.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

M.NAME = 'jdtls'

---@param buf? integer
---@return vim.lsp.Client|nil
function M.client(buf)
  buf = buf or vim.api.nvim_get_current_buf()
  local client = vim.lsp.get_clients({ bufnr = buf, name = M.NAME })[1]

  if client then
    return client
  end

  -- From a non-Java buffer (pom.xml, a template, a panel), use the jdtls of the same project.
  local path = vim.api.nvim_buf_get_name(buf)
  local root = path ~= '' and M.root(path) or vim.fn.getcwd()

  for _, c in ipairs(vim.lsp.get_clients { name = M.NAME }) do
    if c.root_dir == root then
      return c
    end
  end

  return vim.lsp.get_clients({ name = M.NAME })[1]
end

---Whether jdtls is still building or indexing the project, so an empty answer may not be final.
---@param client vim.lsp.Client
---@return boolean
function M.indexing(client)
  return M.status[client.root_dir] == 'indexing'
end

---A buffer jdtls is attached to, for requests that need one.
---@param client vim.lsp.Client
---@return integer|nil
function M.client_buf(client)
  local cur = vim.api.nvim_get_current_buf()

  if client.attached_buffers[cur] then
    return cur
  end

  return next(client.attached_buffers)
end
local roots = require('java-tools.core.jdtls.root')
local startup = require('java-tools.core.jdtls.settings')
local handlers = require('java-tools.core.jdtls.handlers')

M.root = roots.root
M.workspace = roots.workspace
M.cmd = require('java-tools.core.jdtls.cmd').cmd
M.settings = startup.settings
M.bundles = startup.bundles
M.extended_capabilities = startup.extended_capabilities
M.status = handlers.status
M.progress_log = handlers.progress_log
M.remember = handlers.remember
M.shorten = handlers.shorten
M.import_failure = handlers.import_failure

---Client capabilities, with what completion plugins add.
---@return lsp.ClientCapabilities
function M.capabilities()
  local caps = vim.lsp.protocol.make_client_capabilities()

  local ok, cmp = pcall(require, 'cmp_nvim_lsp')

  if ok then
    caps = vim.tbl_deep_extend('force', caps, cmp.default_capabilities())
  end

  local ok2, blink = pcall(require, 'blink.cmp')

  if ok2 and blink.get_lsp_capabilities then
    caps = blink.get_lsp_capabilities(caps)
  end

  caps.workspace = caps.workspace or {}
  caps.workspace.executeCommand = { dynamicRegistration = false }
  caps.textDocument.completion.completionItem.snippetSupport = true

  return caps
end

local failed = {} ---@type table<string, boolean>

---Registers the `jdtls` config and enables it for Java buffers.
function M.enable()
  if M.enabled then
    return
  end

  M.enabled = true
  M.watch_saves()

  -- jdtls asks the client which extra bundles to reload. Ours are fixed at start.
  vim.lsp.commands['_java.reloadBundles.command'] = function()
    return {}
  end

  local all_handlers = vim.deepcopy(handlers.handlers)

  require('java-tools.core.tools').each('handlers', function(_, hs)
    for method, h in pairs(hs) do
      all_handlers[method] = h
    end
  end)

  ---@type vim.lsp.Config
  local ours = {
    filetypes = { 'java' },
    root_dir = function(buf, on_dir)
      local path = vim.api.nvim_buf_get_name(buf)

      if path == '' or path:match('^jdt://') then
        -- Decompiled classes attach to the client of the buffer they came from, see the decompile tool.
        return
      end

      local root = M.root(path)

      require('java-tools.core.trust').check(root, function()
        on_dir(root)
      end)
    end,
    cmd = function(dispatchers, cfg)
      local cmd, err = M.cmd(cfg.root_dir)

      if not cmd then
        if not failed[err] then
          failed[err] = true
          util.error(err --[[@as string]])
        end

        error(err)
      end

      return vim.lsp.rpc.start(require('java-tools.core.guard').wrap(cmd), dispatchers, { cwd = cfg.root_dir })
    end,
    capabilities = M.capabilities(),
    handlers = all_handlers,
    before_init = function(params, cfg)
      local settings = { java = M.settings(cfg.root_dir) }
      cfg.settings = settings
      params.initializationOptions = {
        bundles = M.bundles(),
        workspaceFolders = { vim.uri_from_fname(cfg.root_dir) },
        settings = settings,
        extendedClientCapabilities = M.extended_capabilities,
      }
    end,
    on_init = function(client)
      handlers.set_status(client, 'starting')

      -- before_init fills config.settings after the client copied it, so copy it again:
      -- jdtls asks for settings through workspace/configuration too.
      client.settings = client.config.settings
      client:notify('workspace/didChangeConfiguration', { settings = client.settings })
    end,
    on_attach = function(client, buf)
      require('java-tools.core.tools').each('on_attach', function(_, fn)
        fn(client, buf)
      end)
    end,
    on_exit = vim.schedule_wrap(function(_, _, client_id)
      for root, _ in pairs(M.status) do
        local alive = false

        for _, c in ipairs(vim.lsp.get_clients { name = M.NAME }) do
          if c.root_dir == root and c.id ~= client_id then
            alive = true
          end
        end

        if not alive then
          M.status[root] = nil
          handlers.busy[root] = nil
        end
      end

      vim.cmd.redrawstatus { bang = true }
    end),
  }

  local others = vim.lsp.config[M.NAME] or {}
  vim.lsp.config(M.NAME, vim.tbl_deep_extend('force', others, ours))
  vim.lsp.enable(M.NAME)
end

-- How long jdtls gets to shut down by itself before it's stopped for good.
M.STOP_GRACE_MS = 3000

function M.stop()
  for _, c in ipairs(vim.lsp.get_clients { name = M.NAME }) do
    c:stop()

    vim.defer_fn(function()
      if not c:is_stopped() then
        c:stop(true)
      end
    end, M.STOP_GRACE_MS)
  end
end

---Restarts every jdtls. `clean` also wipes their workspace data, which fixes most stuck imports.
---@param clean? boolean
function M.restart(clean)
  local clients = vim.lsp.get_clients { name = M.NAME }
  local bufs = {}

  for _, c in ipairs(clients) do
    for b in pairs(c.attached_buffers) do
      table.insert(bufs, b)
    end

    if clean and c.root_dir then
      vim.fn.delete(M.workspace(c.root_dir), 'rf')
    end

    c:stop(true)
  end

  if clean and #clients == 0 then
    local root = M.root(vim.api.nvim_buf_get_name(0))
    vim.fn.delete(M.workspace(root), 'rf')
  end

  failed = {}

  vim.defer_fn(function()
    for _, b in ipairs(bufs) do
      if vim.api.nvim_buf_is_valid(b) then
        vim.api.nvim_exec_autocmds('FileType', { buffer = b, modeline = false })
      end
    end

    if #bufs == 0 and vim.bo.filetype == 'java' then
      vim.api.nvim_exec_autocmds('FileType', { buffer = 0, modeline = false })
    end
  end, 1000)
end

---Sends a request to the jdtls of `buf` and calls back with the result.
---@param method string
---@param params any
---@param cb fun(err: lsp.ResponseError|nil, result: any, client: vim.lsp.Client)
---@param buf? integer
function M.request(method, params, cb, buf)
  local client = M.client(buf)

  if not client then
    util.warn('jdtls is not running for this project')
    return
  end

  ---@diagnostic disable-next-line: param-type-mismatch
  client:request(method, params, function(err, result)
    cb(err, result, client)
  end, M.client_buf(client))
end

---Runs a jdtls command.
---@param command string
---@param arguments? any[]
---@param cb? fun(err: lsp.ResponseError|nil, result: any)
---@param buf? integer
function M.execute(command, arguments, cb, buf)
  M.request('workspace/executeCommand', { command = command, arguments = arguments }, function(err, result)
    if cb then
      cb(err, result)
    elseif err then
      util.error(command .. ': ' .. (err.message or vim.inspect(err)))
    end
  end, buf)
end

---Tells jdtls about saved files it isn't attached to, like migrations and
---application.properties, so they reach target/classes before the next run.
---
---Neovim's own file watching would start one inotify process per pattern jdtls asks
---for, which can hit the system's inotify limit. One notification per save can't.
function M.watch_saves()
  local existed = {} ---@type table<integer, boolean>
  local group = vim.api.nvim_create_augroup('java-tools.jdtls.saves', { clear = true })

  vim.api.nvim_create_autocmd('BufWritePre', {
    group = group,
    callback = function(args)
      existed[args.buf] = util.exists(vim.api.nvim_buf_get_name(args.buf))
    end,
  })

  vim.api.nvim_create_autocmd('BufWritePost', {
    group = group,
    callback = function(args)
      local path = vim.api.nvim_buf_get_name(args.buf)

      if path == '' or vim.lsp.get_clients({ bufnr = args.buf, name = M.NAME })[1] then
        return
      end

      for _, c in ipairs(vim.lsp.get_clients { name = M.NAME }) do
        if c.root_dir and vim.startswith(path, c.root_dir .. '/') then
          -- 1 is Created, 2 is Changed.
          local change = { uri = vim.uri_from_fname(path), type = existed[args.buf] and 2 or 1 }
          c:notify('workspace/didChangeWatchedFiles', { changes = { change } })
        end
      end

      existed[args.buf] = nil
    end,
  })
end

---Builds the workspace incrementally, so a launch uses current classes and resources.
---Must run inside |java-tools.async| `run`.
---@param client vim.lsp.Client
---@return boolean ok false only when the build failed outright
function M.build(client)
  local async = require('java-tools.core.async')
  local err, status = async.request(client, 'java/buildWorkspace', false, M.client_buf(client))

  if err then
    util.warn('Build failed: ' .. (err.message or ''))
    return true
  end

  -- 0 is FAILED. 2 means compile errors elsewhere, which shouldn't stop a launch.
  if status == 0 then
    util.error('The build failed. Fix the errors first.')
    return false
  end

  return true
end

---Pushes changed settings to every running jdtls.
function M.push_settings()
  for _, c in ipairs(vim.lsp.get_clients { name = M.NAME }) do
    local settings = { java = M.settings(c.root_dir) }
    c.settings = settings
    c:notify('workspace/didChangeConfiguration', { settings = settings })
  end
end

return M
