---@mod java-tools.async coroutine helpers
---
---@brief [[
---Lets a tool write a chain of server requests and prompts as straight-line code.
---
--->lua
---  async.run(function()
---    local err, status = async.request(client, 'java/checkToStringStatus', params, buf)
---    local fields = ui.pick_many(status.fields, 'Fields')
---  end)
---<
---@brief ]]

local M = {}

---Runs `fn` in a coroutine and reports errors instead of losing them.
---@param fn fun()
function M.run(fn)
  local co = coroutine.create(fn)
  local ok, err = coroutine.resume(co)

  if not ok then
    require('java-tools.core.util').error(debug.traceback(co, tostring(err)))
  end
end

---Resumes `co` with the given values, on the main loop.
---@param co thread
local function resumer(co)
  return function(...)
    local args = { ... }
    local n = select('#', ...)

    vim.schedule(function()
      local ok, err = coroutine.resume(co, unpack(args, 1, n))

      if not ok then
        require('java-tools.core.util').error(debug.traceback(co, tostring(err)))
      end
    end)
  end
end

---Calls `fn(..., callback)` and waits for the callback inside a coroutine.
---@param fn function
---@param ... any arguments before the callback
---@return any ...
function M.await(fn, ...)
  local co = coroutine.running()
  assert(co, 'async.await must run inside async.run')
  local args = { ... }
  local n = select('#', ...)
  args[n + 1] = resumer(co)
  fn(unpack(args, 1, n + 1))

  return coroutine.yield()
end

---Sends an LSP request and waits for it.
---@param client vim.lsp.Client
---@param method string
---@param params any
---@param buf? integer
---@return lsp.ResponseError|nil err, any result
function M.request(client, method, params, buf)
  local co = coroutine.running()
  assert(co, 'async.request must run inside async.run')
  local resume = resumer(co)

  ---@diagnostic disable-next-line: param-type-mismatch
  local ok = client:request(method, params, function(err, result)
    resume(err, result)
  end, buf)

  if not ok then
    return { code = -32603, message = 'The server is not running' }, nil
  end

  return coroutine.yield()
end

---Runs a `workspace/executeCommand` and waits for it.
---@param client vim.lsp.Client
---@param command string
---@param arguments? any[]
---@param buf? integer
---@return lsp.ResponseError|nil err, any result
function M.command(client, command, arguments, buf)
  return M.request(client, 'workspace/executeCommand', { command = command, arguments = arguments }, buf)
end

---Waits for `vim.ui.select` inside a coroutine.
---@generic T
---@param items T[]
---@param opts table
---@return T|nil
function M.select(items, opts)
  -- Pickers like Telescope answer from inside their insert-mode prompt mapping. Going on
  -- once that mapping is done, in normal mode, keeps a file the caller opens next out of
  -- insert mode.
  local picked = M.await(function(list, o, cb)
    vim.ui.select(list, o, function(choice)
      vim.schedule(function()
        if vim.fn.mode() == 'i' then
          vim.cmd.stopinsert()
        end

        cb(choice)
      end)
    end)
  end, items, opts)

  return picked
end

---Waits for `vim.ui.input` inside a coroutine.
---@param opts table
---@return string|nil
function M.input(opts)
  return M.await(require('java-tools.core.ui').prompt, opts)
end

---Waits `ms` milliseconds inside a coroutine.
---@param ms integer
function M.sleep(ms)
  local co = coroutine.running()
  vim.defer_fn(function()
    coroutine.resume(co)
  end, ms)
  coroutine.yield()
end

return M
