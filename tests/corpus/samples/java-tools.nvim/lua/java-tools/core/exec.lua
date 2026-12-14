---@mod java-tools.exec commands that do not block
---
---@brief [[
---Starts a command and calls back when it is done, with the output, or nil and the error, so
---the editor never waits for it. The process is stopped when Neovim exits.
---@brief ]]

local M = {}

---Runs `cmd` and calls `cb` on the main loop when it ends.
---@param cmd string[]
---@param opts? vim.SystemOpts `text` is on by default. `timeout` stops a command that hangs.
---@param cb fun(stdout: string|nil, err: string|nil, stderr: string|nil) Stderr of a command that worked too.
function M.run(cmd, opts, cb)
  local ok, err = pcall(
    require('java-tools.core.children').system,
    cmd,
    vim.tbl_extend('force', { text = true }, opts or {}),
    function(res)
      vim.schedule(function()
        if res.code == 0 then
          cb(res.stdout, nil, res.stderr)
        else
          cb(nil, (res.stderr ~= '' and res.stderr or res.stdout or ''):sub(1, 2000))
        end
      end)
    end
  )

  -- A command that is not installed fails to start, and callers still get their callback.
  if not ok then
    vim.schedule(function()
      cb(nil, tostring(err))
    end)
  end
end

return M
