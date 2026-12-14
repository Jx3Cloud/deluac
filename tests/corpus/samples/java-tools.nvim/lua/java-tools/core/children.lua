---@mod java-tools.children processes that end with Neovim
---
---@brief [[
---`vim.system` children keep running after `:qa!`. A long download, a test JVM or a build
---started through `track` is sent SIGTERM when Neovim is about to exit.
---@brief ]]

local M = {}

---@type vim.SystemObj[]
local tracked = {}

local registered = false

---Stops everything that is still running.
function M.kill_all()
  for _, obj in ipairs(tracked) do
    pcall(obj.kill, obj, 15)
  end

  tracked = {}
end

---Remembers a process so it is stopped when Neovim exits. Finished ones are dropped.
---@param obj vim.SystemObj|nil what `vim.system` returned
---@return vim.SystemObj|nil obj the same object
function M.track(obj)
  if not obj then
    return obj
  end

  if not registered then
    registered = true
    vim.api.nvim_create_autocmd('VimLeavePre', {
      group = vim.api.nvim_create_augroup('java-tools.children', { clear = true }),
      callback = M.kill_all,
    })
  end

  tracked = vim.tbl_filter(function(o)
    return not o:is_closing()
  end, tracked)
  table.insert(tracked, obj)

  return obj
end

---`vim.system` for a long-running command, tracked from the start.
---@param cmd string[]
---@param opts? vim.SystemOpts
---@param on_exit? fun(res: vim.SystemCompleted)
---@return vim.SystemObj
function M.system(cmd, opts, on_exit)
  return M.track(vim.system(cmd, opts, on_exit)) --[[@as vim.SystemObj]]
end

return M
