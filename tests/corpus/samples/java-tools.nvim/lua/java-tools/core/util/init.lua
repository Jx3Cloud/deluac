---@mod java-tools.util shared helpers
---
---@brief [[
---Notifications, paths, files, buffers and positions that every tool uses.
---@brief ]]

local M = vim.tbl_extend(
  'error',
  {},
  require('java-tools.core.util.files'),
  require('java-tools.core.util.buffers'),
  require('java-tools.core.util.text')
)

M.is_win = vim.fn.has('win32') == 1
M.sep = M.is_win and ';' or ':'

---@param msg string
---@param level? integer
function M.notify(msg, level)
  level = level or vim.log.levels.INFO

  vim.schedule(function()
    -- A prompt that just closed still holds the command line. Without a redraw the
    -- message lands under it and Neovim stops on "Press ENTER". Info messages stay one line.
    if level < vim.log.levels.WARN and not msg:find('\n') then
      vim.cmd.redraw()
    end

    vim.notify(msg, level, { title = 'Java' })
  end)
end

---@param msg string
function M.warn(msg)
  M.notify(msg, vim.log.levels.WARN)
end

---@param msg string
function M.error(msg)
  M.notify(msg, vim.log.levels.ERROR)
end

---Debounces `fn` by `ms`. Calls in the window collapse into the last one.
---@param ms integer
---@param fn function
---@return function
function M.debounce(ms, fn)
  local timer = vim.uv.new_timer()

  return function(...)
    local args = { ... }
    timer:stop()
    timer:start(ms, 0, function()
      vim.schedule(function()
        fn(unpack(args))
      end)
    end)
  end
end

---Fetches a URL with curl, https only. Calls back on the main loop with the body or an error.
---See |java-tools.http|.
---@param url string
---@param cb fun(body: string|nil, err: string|nil)
---@param opts? java-tools.http.Opts
function M.http(url, cb, opts)
  require('java-tools.core.http').get(url, cb, opts)
end

---Decodes JSON without raising.
---@param s string|nil
---@return any
function M.json(s)
  if not s or s == '' then
    return nil
  end

  local ok, v = pcall(vim.json.decode, s, { luanil = { object = true, array = true } })

  return ok and v or nil
end

return M
