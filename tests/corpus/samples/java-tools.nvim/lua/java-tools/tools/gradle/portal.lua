---@mod java-tools.tools.gradle.portal Gradle plugin portal
---
---@brief [[
---Plugin ids and their versions from plugins.gradle.org. Versions come from the
---plugin marker artifact `<id>:<id>.gradle.plugin` through the same client and cache
---as Maven Central. Searches read the portal's result page and are cached for a day.
---
---Like the Central lookups, the `peek` functions answer from the cache and fetch in
---the background, so completion and hints never wait on the network.
---@brief ]]

local central = require('java-tools.tools.maven.central')
local util = require('java-tools.core.util')

local M = {}

M.SEARCH = 'https://plugins.gradle.org/search?term='

local DAY = 24 * 3600
local inflight = {} ---@type table<string, boolean>

---The marker artifact that carries the versions of a plugin id.
---@param id string
---@return string
function M.marker(id)
  return id .. '.gradle.plugin'
end

---Plugin ids in the HTML of a portal search page, in result order.
---@param html string
---@return string[]
function M.parse_search(html)
  local ids, seen = {}, {}

  for id in html:gmatch('href="/plugin/([%w%.%-_]+)"') do
    if not seen[id] then
      seen[id] = true
      table.insert(ids, id)
    end
  end

  return ids
end

---Plugin ids matching a search term, from the cache. While a fetch runs it is nil.
---@param term string
---@param on_ready? fun() runs when a fetch started here finishes
---@return string[]|nil
function M.peek_search(term, on_ready)
  local key = 'portal-search-' .. term
  local hit = central.cached(key, DAY)

  if hit then
    return hit
  end

  if not inflight[key] then
    inflight[key] = true

    util.http(M.SEARCH .. central.encode(term), function(body)
      inflight[key] = nil

      if body then
        central.store(key, M.parse_search(body))
      end

      if on_ready then
        on_ready()
      end
    end)
  end
end

---Cached versions of a plugin, newest first, or nil while a fetch runs.
---@param id string
---@param on_ready? fun()
---@return string[]|nil
function M.peek_versions(id, on_ready)
  return central.peek_versions(id, M.marker(id), on_ready, central.PORTAL)
end

---The newest release of a plugin, fetched when it is not cached.
---@param id string
---@param cb fun(version: string|nil)
---@param current? string a pre-release here allows pre-releases
function M.latest(id, cb, current)
  central.versions(id, M.marker(id), function(versions)
    cb(central.latest_stable(versions, current))
  end, central.PORTAL)
end

return M
