---@mod java-tools.guard servers that end with Neovim
---
---@brief [[
---jdtls and the other Java servers keep running when the Neovim that started them
---is killed instead of quitting, and each holds hundreds of megabytes. `wrap` starts
---a server through a small shell that watches this Neovim and stops the server as
---soon as Neovim is gone. A normal shutdown still goes through LSP as before.
---@brief ]]

local M = {}

-- `exec 3<&0` keeps the server's stdin on the LSP pipe. A background job in a
-- non-interactive shell would get /dev/null otherwise.
local SCRIPT = [[
nvim=$1
shift
exec 3<&0
"$@" <&3 &
server=$!
trap 'kill "$server" 2>/dev/null' TERM INT HUP
while kill -0 "$server" 2>/dev/null; do
  if ! kill -0 "$nvim" 2>/dev/null; then
    kill "$server" 2>/dev/null
    break
  fi
  sleep 2
done
wait "$server"
]]

---A server command that ends when this Neovim ends. Unchanged on Windows, where
---child processes are already tied to the job.
---@param cmd string[]
---@return string[]
function M.wrap(cmd)
  if vim.fn.has('win32') == 1 or vim.fn.executable('sh') == 0 then
    return cmd
  end

  return vim.list_extend({ 'sh', '-c', SCRIPT, 'java-tools-guard', tostring(vim.fn.getpid()) }, cmd)
end

return M
