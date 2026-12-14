---@mod java-tools.java.index.events file system events for the index
---
---@brief [[
---Tells the index when Java files appear, change or go away under its source
---directories, so it does not have to look now and then.
---
---libuv watches a whole directory tree on macOS and Windows. On Linux inotify watches one
---directory at a time, so a tree would need a watch per folder, and `watch` gives up there.
---The index then rereads the tree when Neovim gains focus or a shell command finishes,
---and now and then while it is used.
---@brief ]]

local M = {}

---Whether one watch covers a whole directory tree on this platform.
---@return boolean
function M.recursive()
  local name = vim.uv.os_uname().sysname

  return name == 'Darwin' or name == 'Windows_NT'
end

---Starts watching directories. `on_change` runs, in the main loop, for every event.
---@param dirs string[]
---@param on_change fun()
---@return uv.uv_fs_event_t[] handles Empty when nothing is watched.
function M.watch(dirs, on_change)
  local handles = {}

  if not M.recursive() then
    return handles
  end

  for _, dir in ipairs(dirs) do
    local handle = vim.uv.new_fs_event()

    if handle then
      local ok = handle:start(dir, { recursive = true }, vim.schedule_wrap(on_change))

      if ok == 0 then
        table.insert(handles, handle)
      else
        handle:close()
      end
    end
  end

  return handles
end

---Stops watching.
---@param handles uv.uv_fs_event_t[]
function M.stop(handles)
  for _, handle in ipairs(handles) do
    if not handle:is_closing() then
      handle:stop()
      handle:close()
    end
  end
end

return M
