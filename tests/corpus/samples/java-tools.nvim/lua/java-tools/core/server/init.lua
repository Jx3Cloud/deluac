---@mod java-tools.server the in-process language server
---
---@brief [[
---A language server that runs inside Neovim, named `java-tools`. It has no process of
---its own: tools register providers and it answers completion, hover, definition,
---references, code actions, code lenses and diagnostics with them.
---
---That way what java-tools knows (JPQL, Flyway schemas, Thymeleaf models, Maven
---coordinates) reaches any completion plugin and every |lsp| feature, and it
---shows up next to jdtls without a second keymap.
---
---It attaches to the filetypes the providers ask for.
---@brief ]]

local buffers = require('java-tools.core.server.buffers')
local methods = require('java-tools.core.server.methods')
local providers = require('java-tools.core.server.providers')

local M = {}

M.NAME = 'java-tools'

local timers = {} ---@type table<integer, uv.uv_timer_t>

M.track = buffers.track

---Drops everything held for a buffer: the per-buffer caches providers registered with
---`track`, and its diagnostics timer.
---@param buf integer
function M.forget(buf)
  buffers.forget(buf)

  local timer = timers[buf]

  if timer then
    timer:stop()
    timer:close()
    timers[buf] = nil
  end
end

vim.api.nvim_create_autocmd('BufWipeout', {
  group = vim.api.nvim_create_augroup('java-tools.server.forget', { clear = true }),
  callback = function(args)
    M.forget(args.buf)
  end,
})

M.filetypes = providers.filetypes

---@param uri string
---@param position? lsp.Position
---@return java-tools.server.Ctx|nil
function M.ctx(uri, position)
  return require('java-tools.core.server.context').of(uri, position)
end

local dispatchers ---@type vim.lsp.rpc.Dispatchers|nil

---Recomputes diagnostics of a buffer and publishes them.
---@param buf integer
function M.diagnose(buf)
  if not dispatchers or not vim.api.nvim_buf_is_loaded(buf) then
    return
  end

  local uri = vim.uri_from_bufnr(buf)
  local ctx = M.ctx(uri)

  if not ctx then
    return
  end

  local diagnostics = providers.gather('diagnostics', ctx)

  dispatchers.notification('textDocument/publishDiagnostics', { uri = uri, diagnostics = diagnostics })
end

local DIAGNOSE_DELAY = 400

---Runs diagnostics of a buffer once it has been quiet for a moment. Every request of the
---buffer within that time shares the run.
---@param buf integer
local function schedule_diagnose(buf)
  local timer = timers[buf]

  if not timer then
    timer = vim.uv.new_timer() --[[@as uv.uv_timer_t]]
    timers[buf] = timer
  end

  timer:start(DIAGNOSE_DELAY, 0, function()
    vim.schedule(function()
      M.diagnose(buf)
    end)
  end)
end

---Recomputes diagnostics of the attached buffers of a project, after its declarations
---changed. The buffer that was edited has its own request pending, and this one joins it.
---@param root? string Every project when nil.
function M.diagnose_all(root)
  local client = vim.lsp.get_clients({ name = M.NAME })[1]

  if not client then
    return
  end

  local project = require('java-tools.core.project')

  for buf in pairs(client.attached_buffers) do
    if not root or project.root(vim.api.nvim_buf_get_name(buf)) == root then
      schedule_diagnose(buf)
    end
  end
end

local notifications = {
  ['textDocument/didOpen'] = function(params)
    schedule_diagnose(vim.uri_to_bufnr(params.textDocument.uri))
  end,
  ['textDocument/didChange'] = function(params)
    schedule_diagnose(vim.uri_to_bufnr(params.textDocument.uri))
  end,
  ['textDocument/didSave'] = function(params)
    schedule_diagnose(vim.uri_to_bufnr(params.textDocument.uri))
  end,
}

---The in-process transport: an RPC client object built from the method tables.
---@param d vim.lsp.rpc.Dispatchers
---@return vim.lsp.rpc.PublicClient
local function start(d)
  dispatchers = d
  local closing = false
  local id = 0

  return {
    request = function(method, params, callback)
      id = id + 1
      local fn = methods[method]

      vim.schedule(function()
        if not fn then
          callback(nil, nil)
          return
        end

        local ok, res = pcall(fn, params or {})

        if ok and type(res) == 'table' and res.later then
          res.later(function(value)
            callback(nil, value)
          end)
        elseif ok then
          -- Over a real pipe JSON null decodes to nil, and Neovim's handlers expect
          -- that. vim.NIL would reach them as a table to index and crash hover.
          callback(nil, res ~= vim.NIL and res or nil)
        else
          callback({ code = -32603, message = tostring(res) }, nil)
        end
      end)

      return true, id
    end,
    notify = function(method, params)
      local fn = notifications[method]

      if fn then
        vim.schedule(function()
          pcall(fn, params or {})
        end)
      elseif method == 'exit' then
        closing = true
        dispatchers = nil
        vim.schedule(function()
          d.on_exit(0, 0)
        end)
      end

      return true
    end,
    is_closing = function()
      return closing
    end,
    terminate = function()
      closing = true
    end,
  }
end

function M.enable()
  if M.enabled then
    return
  end

  M.enabled = true

  vim.lsp.config(M.NAME, {
    cmd = start,
    filetypes = M.filetypes(),
    root_dir = function(buf, on_dir)
      local path = vim.api.nvim_buf_get_name(buf)

      if path ~= '' and not path:match('^%a+://') then
        on_dir(require('java-tools.core.jdtls').root(path))
      end
    end,
    -- One server for every project. Providers find the root of each buffer themselves.
    -- Neovim asks this about every running client, so it must check the name.
    reuse_client = function(client)
      return client.name == M.NAME
    end,
  })
  -- Enabling also attaches to buffers that are already open.
  vim.lsp.enable(M.NAME)
end

---The transport, for specs.
M._start = start

return M
