---@mod java-tools.tools.spring.initializr.metadata start.spring.io client
---
---@brief [[
---Reads the Spring Initializr metadata (cached for a day) and builds the URLs that
---generate a project or a build file. The service URL can be changed with
---`tools.initializr.url` for a company Initializr.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

local TTL = 24 * 3600
local FILE = vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'initializr.json')

---@return string
function M.url()
  local opts = require('java-tools.config.internal').tool('initializr')
  return (opts.url or 'https://start.spring.io'):gsub('/$', '')
end

local memory

---@param cb fun(meta: table|nil, err: string|nil)
function M.fetch(cb)
  if memory and os.time() - memory.at < TTL then
    return cb(memory.meta)
  end

  local mtime = util.mtime(FILE)

  if mtime and os.time() - mtime < TTL then
    local cached = util.json(util.read_file(FILE))

    if cached and cached.url == M.url() then
      memory = { at = mtime, meta = cached.meta }
      return cb(cached.meta)
    end
  end

  util.http(M.url(), function(body, err)
    local meta = util.json(body)

    if not meta or not meta.dependencies then
      -- A stale cache beats nothing.
      local stale = util.json(util.read_file(FILE))
      return cb(stale and stale.meta, err or ('unexpected answer from ' .. M.url()))
    end

    memory = { at = os.time(), meta = meta }
    pcall(util.write_file, FILE, vim.json.encode { url = M.url(), meta = meta })
    cb(meta)
  end, { headers = { Accept = 'application/vnd.initializr.v2.2+json' } })
end

---Whether a Spring Boot version is inside an Initializr range: `4.0.0` (at least)
---or `[4.0.0,4.3.0-M1)`.
---@param range string|nil
---@param version string
---@return boolean
function M.in_range(range, version)
  return require('java-tools.core.version').match(version, range)
end

---Query string of a request.
---@param params table<string, string>
---@return string
function M.query(params)
  local enc = require('java-tools.tools.maven.central').encode
  local parts = {}

  for k, v in pairs(params) do
    if v and v ~= '' then
      table.insert(parts, k .. '=' .. enc(v))
    end
  end

  table.sort(parts)

  return table.concat(parts, '&')
end

---@class java-tools.initializr.Request
---@field type string maven-project, gradle-project or gradle-project-kotlin
---@field bootVersion string
---@field javaVersion string
---@field packaging string
---@field groupId string
---@field artifactId string
---@field name string
---@field description string
---@field packageName string
---@field version string
---@field dependencies string[]
---@field language? string java, kotlin or groovy
---@field configurationFileFormat? string properties or yaml

---@param req java-tools.initializr.Request
---@return table<string, string>
local function params(req)
  return {
    type = req.type,
    language = req.language or 'java',
    configurationFileFormat = req.configurationFileFormat or 'properties',
    bootVersion = req.bootVersion,
    javaVersion = req.javaVersion,
    packaging = req.packaging,
    groupId = req.groupId,
    artifactId = req.artifactId,
    name = req.name,
    description = req.description,
    packageName = req.packageName,
    version = req.version,
    baseDir = req.artifactId,
    dependencies = table.concat(req.dependencies, ','),
  }
end

---URL of the project zip.
---@param req java-tools.initializr.Request
---@return string
function M.zip_url(req)
  return M.url() .. '/starter.zip?' .. M.query(params(req))
end

---URL of the build file alone. Gradle projects get the Groovy build.gradle either way
---(the service has no .kts endpoint); only its dependency lines are used.
---@param req java-tools.initializr.Request
---@return string url
function M.build_url(req)
  local p = params(req)
  local maven = req.type:match('^maven') ~= nil
  p.type = maven and 'maven-build' or 'gradle-build'
  p.baseDir = nil

  return M.url() .. '/' .. (maven and 'pom.xml' or 'build.gradle') .. '?' .. M.query(p)
end

return M
