---@mod java-tools.tools.maven.central.cache the Maven Central cache
---
---@brief [[
---Keeps what Central answered in memory and on disk (stdpath('cache')/java-tools/central),
---so completion and upgrade checks don't hit the network twice.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

M.DAY = 24 * 3600
local memory = {} ---@type table<string, { at: number, value: any }>

---@return string
local function cache_dir()
  return vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'central')
end

---@param key string
---@return string
local function cache_file(key)
  return vim.fs.joinpath(cache_dir(), (key:gsub('[^%w._-]', '_')) .. '.json')
end

local BACKOFF = 300
local running = {} ---@type table<string, boolean>
local failures = {} ---@type table<string, number>

---Forgets what is held in memory and which fetches ran. The files on disk stay.
function M.reset()
  memory, running, failures = {}, {}, {}
end

---Claims the background fetch of `key`. False when one is running already or the last
---one failed a moment ago, so a network that is down costs one request, not one per keystroke.
---@param key string
---@return boolean
function M.claim(key)
  if running[key] or os.time() - (failures[key] or 0) < BACKOFF then
    return false
  end

  running[key] = true

  return true
end

---Ends the fetch of `key`, remembering when it failed.
---@param key string
---@param err? string
function M.release(key, err)
  running[key] = nil
  failures[key] = err and os.time() or nil
end

---@param key string
---@param ttl number seconds
---@return any|nil
function M.cached(key, ttl)
  local now = os.time()
  local hit = memory[key]

  if hit and now - hit.at < ttl then
    return hit.value
  end

  local file = cache_file(key)
  local mtime = util.mtime(file)

  if mtime and now - mtime < ttl then
    local value = util.json(util.read_file(file))

    if value ~= nil then
      memory[key] = { at = mtime, value = value }
      return value
    end
  end
end

---@param key string
---@param value any
function M.store(key, value)
  memory[key] = { at = os.time(), value = value }
  pcall(util.write_file, cache_file(key), vim.json.encode(value))
end

return M
