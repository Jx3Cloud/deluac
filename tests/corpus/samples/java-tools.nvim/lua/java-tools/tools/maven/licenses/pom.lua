---@mod java-tools.tools.maven.licenses.pom the license of an artifact
---
---@brief [[
---Reads the `<licenses>` of an artifact's POM from Maven Central, following `<parent>`
---when the POM names none. What each POM says is cached on disk, a released POM never
---changes, so a report asks Central only about artifacts it has not seen.
---@brief ]]

local cache = require('java-tools.tools.maven.central.cache')
local central = require('java-tools.tools.maven.central')
local pom = require('java-tools.tools.maven.pom')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

local MAX_DEPTH = 6
local TTL = 365 * cache.DAY

---@class java-tools.License
---@field name string
---@field url string|nil

---What one POM says: its licenses and its parent.
---@param text string
---@return { licenses: java-tools.License[], parent: java-tools.Coordinate|nil }
function M.read(text)
  local info = pom.read(text)
  local out = { licenses = {} }
  local list = info.project and pom.child(info.project, 'licenses')

  for _, l in ipairs(list and list.children or {}) do
    local name = pom.child_text(l, 'name')

    if name then
      table.insert(out.licenses, { name = name, url = pom.child_text(l, 'url') })
    end
  end

  if info.parent and info.parent.g and info.parent.a and version.safe(info.parent.v) then
    out.parent = { g = info.parent.g, a = info.parent.a, v = info.parent.v }
  end

  return out
end

---@param c java-tools.Coordinate
---@param cb fun(entry: table|nil, err: string|nil)
local function load(c, cb)
  local key = ('license-%s:%s:%s'):format(c.g, c.a, c.v)
  local hit = cache.cached(key, TTL)

  if hit then
    return cb(hit)
  end

  if not (c.g:match('^[%w._-]+$') and c.a:match('^[%w._-]+$') and version.safe(c.v)) then
    return cb(nil, 'not a coordinate')
  end

  local url = ('%s%s/%s/%s/%s-%s.pom'):format(central.REPO, c.g:gsub('%.', '/'), c.a, c.v, c.a, c.v)

  util.http(url, function(body, err)
    if not body then
      return cb(nil, err)
    end

    local entry = M.read(body)
    cache.store(key, entry)
    cb(entry)
  end)
end

---The licenses of an artifact: its POM's, or the nearest parent's that names any.
---@param c java-tools.Coordinate
---@param cb fun(licenses: java-tools.License[]|nil, err: string|nil) Nil when its POM could not be read.
---@param depth? integer
function M.of(c, cb, depth)
  load(c, function(entry, err)
    if not entry then
      return cb(nil, err)
    end

    if #entry.licenses > 0 or not entry.parent or (depth or 1) >= MAX_DEPTH then
      return cb(entry.licenses)
    end

    M.of(entry.parent, cb, (depth or 1) + 1)
  end)
end

return M
