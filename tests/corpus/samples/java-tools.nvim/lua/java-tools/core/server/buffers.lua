---@mod java-tools.server.buffers per-buffer caches of the server's providers
---
---@brief [[
---Providers keep what they worked out for a buffer in a table keyed by buffer number.
---Registering that table with `track` is all it takes to have its entry dropped when the
---buffer goes away, without an autocmd of their own.
---@brief ]]

local M = {}

local tracked = {} ---@type table<integer, any>[]

---Registers a table keyed by buffer number.
---@generic T: table
---@param cache T
---@return T
function M.track(cache)
  table.insert(tracked, cache)

  return cache
end

---Drops the entry of a buffer from every registered table.
---@param buf integer
function M.forget(buf)
  for _, cache in ipairs(tracked) do
    cache[buf] = nil
  end
end

return M
