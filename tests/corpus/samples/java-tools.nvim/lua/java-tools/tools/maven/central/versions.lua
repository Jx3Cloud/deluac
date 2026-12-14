---@mod java-tools.tools.maven.central.versions artifact versions from a repository
---
---@brief [[
---Reads every published version of an artifact from `maven-metadata.xml`, picks the
---newest stable one, and finds what a Spring Boot version manages.
---@brief ]]

local cache = require('java-tools.tools.maven.central.cache')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

M.REPO = 'https://repo1.maven.org/maven2/'
M.PORTAL = 'https://plugins.gradle.org/m2/'

---Cache key of the versions of an artifact in a repository.
---@param g string
---@param a string
---@param repo? string
---@return string
function M.versions_key(g, a, repo)
  return 'versions-' .. (repo and (repo:gsub('[^%w]', '') .. '-') or '') .. g .. '-' .. a
end

---Every published version of an artifact, newest first.
---@param g string
---@param a string
---@param cb fun(versions: string[], err: string|nil)
---@param repo? string repository base url, Maven Central by default
function M.versions(g, a, cb, repo)
  local key = M.versions_key(g, a, repo)
  local hit = cache.cached(key, cache.DAY)

  if hit then
    return cb(hit)
  end

  local url = (repo or M.REPO) .. g:gsub('%.', '/') .. '/' .. a .. '/maven-metadata.xml'

  util.http(url, function(body, err)
    if err or not body then
      return cb({}, err or 'no metadata')
    end

    local versions = {}

    for v in body:gmatch('<version>%s*([^<%s]+)%s*</version>') do
      -- A version ends up in paths, poms and build scripts, so a response can't choose an odd one.
      if version.safe(v) then
        table.insert(versions, v)
      end
    end

    table.sort(versions, function(x, y)
      return version.compare(x, y) > 0
    end)

    cache.store(key, versions)
    cb(versions)
  end)
end

---The newest version worth upgrading to from `current`: no pre-releases unless
---`current` is one.
---@param versions string[] newest first
---@param current? string
---@return string|nil
function M.latest_stable(versions, current)
  local allow_pre = current and version.is_prerelease(current)

  for _, v in ipairs(versions) do
    if allow_pre or not version.is_prerelease(v) then
      return v
    end
  end
end

---@param g string
---@param a string
---@param cb fun(version: string|nil)
---@param current? string
function M.latest(g, a, cb, current)
  M.versions(g, a, function(versions)
    cb(M.latest_stable(versions, current))
  end)
end

---Coordinates a Spring Boot version manages: `g:a` of each managed artifact,
---plus `g:*` for every group an imported BOM covers.
---@param boot string Spring Boot version
---@param cb fun(managed: table<string, boolean>)
function M.boot_managed(boot, cb)
  local key = 'boot-managed-' .. boot
  local hit = cache.cached(key, 3650 * cache.DAY)

  if hit then
    return cb(hit)
  end

  local url = ('%sorg/springframework/boot/spring-boot-dependencies/%s/spring-boot-dependencies-%s.pom'):format(
    M.REPO,
    boot,
    boot
  )

  util.http(url, function(body)
    local managed = {}
    local dm = (body or ''):match('<dependencyManagement>(.-)</dependencyManagement>') or ''

    for dep in dm:gmatch('<dependency>(.-)</dependency>') do
      local g = dep:match('<groupId>%s*([^<%s]+)')
      local a = dep:match('<artifactId>%s*([^<%s]+)')

      if g and a then
        managed[g .. ':' .. a] = true

        if dep:find('<scope>%s*import%s*</scope>') then
          managed[g .. ':*'] = true
        end
      end
    end

    if next(managed) then
      cache.store(key, managed)
    end

    cb(managed)
  end)
end

---Whether `g:a` is managed by a set from |boot_managed|.
---@param managed table<string, boolean>
---@param g string
---@param a string
---@return boolean
function M.is_managed(managed, g, a)
  return managed[g .. ':' .. a] == true or managed[g .. ':*'] == true
end

return M
