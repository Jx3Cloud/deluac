---@mod java-tools.tools.logging.facts what a project logs with
---
---@brief [[
---Reads the logging libraries and their versions from the build, so every generator and
---check offers only what the project can run: SLF4J 1.7 or 2, Logback 1.2 to 1.5, Log4j2,
---Spring Boot's structured logging from 3.4, the servlet or the reactive stack, and the
---jakarta or javax namespace.
---
---A version the build names wins. Otherwise Spring Boot's own tell: Boot 2 ships SLF4J 1.7 and
---Logback 1.2, Boot 3.0 to 3.2 SLF4J 2.0 and Logback 1.4, Boot 3.3 and later Logback 1.5.
---@brief ]]

local project = require('java-tools.core.project')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

---@class java-tools.logging.Facts
---@field root string
---@field spring boolean A Spring Boot project.
---@field boot? integer Spring Boot major, when the build says which.
---@field boot_minor? integer
---@field java? integer Java major of the build.
---@field jakarta boolean
---@field web? 'servlet'|'reactive'
---@field lombok boolean
---@field tracing boolean Micrometer Tracing or another tracer that fills the MDC.
---@field slf4j? string SLF4J major.minor, nil when the project has no SLF4J or does not say.
---@field has_slf4j boolean
---@field backend? 'logback'|'log4j2'
---@field logback? string Logback major.minor.
---@field log4j2? string Log4j2 version, as far as the build says.
---@field structured boolean Spring Boot has `logging.structured.format`.
---@field fluent boolean SLF4J has the fluent API, so `log.atDebug()`.
---@field disruptor boolean The build has the LMAX Disruptor.
---@field stamp string Changes with the build files.

local VERSION = '([%d][%w.%-]*)'

---The version of an artifact the build names: in a pom, a Gradle coordinate or a property.
---@param text string
---@param artifact string
---@param props string[]
---@return string|nil
local function explicit(text, artifact, props)
  local a = util.pesc(artifact)
  local v = text:match('<artifactId>' .. a .. '</artifactId>%s*<version>([^<]+)</version>')
    or text:match(a .. ':' .. VERSION)

  for _, prop in ipairs(props) do
    local p = util.pesc(prop)

    v = v or text:match('<' .. p .. '>%s*([^<%s]+)') or text:match(p .. '%s*=%s*["\']?' .. VERSION)
  end

  return project.resolve(text, v)
end

---@param v string|nil
---@return string|nil
local function minor(v)
  local p = v and version.parse(v)

  return p and ('%d.%d'):format(p.major, p.minor) or nil
end

---What a Spring Boot release ships.
---@param major integer|nil
---@param mn integer|nil
---@return { slf4j: string, logback: string, log4j2: string }|nil
local function ships(major, mn)
  if major == 2 then
    return { slf4j = '1.7', logback = '1.2', log4j2 = '2.17' }
  elseif major == 3 then
    return { slf4j = '2.0', logback = (mn or 0) >= 3 and '1.5' or '1.4', log4j2 = '2.20' }
  elseif major and major >= 4 then
    return { slf4j = '2.0', logback = '1.5', log4j2 = '2.25' }
  end
end

---@param text string
---@return 'servlet'|'reactive'|nil
local function web_stack(text)
  if text:find('spring-boot-starter-web', 1, true) and not text:find('spring-boot-starter-webflux', 1, true) then
    return 'servlet'
  elseif text:find('webmvc', 1, true) or text:find('spring-webmvc', 1, true) then
    return 'servlet'
  elseif text:find('webflux', 1, true) then
    return 'reactive'
  end
end

local cache = {} ---@type table<string, java-tools.logging.Facts>

---Facts about the logging of the project at `root`.
---@param root string
---@return java-tools.logging.Facts
function M.of(root)
  local p = project.get(root)
  local hit = cache[root]

  if hit and hit.stamp == p.stamp then
    return hit
  end

  local text = p.text
  local boot = p.versions.boot
  local parsed = version.parse(p.spring_boot)
  local ship = ships(boot, parsed and parsed.minor)

  local log4j2 = text:find('spring-boot-starter-log4j2', 1, true) ~= nil
    or text:find('log4j-core', 1, true) ~= nil
    or text:find('log4j-slf4j', 1, true) ~= nil
  local spring = p.uses.spring_boot == true
  local logback = not log4j2 and (spring or text:find('logback', 1, true) ~= nil)
  local has_slf4j = spring or logback or text:find('slf4j', 1, true) ~= nil

  local slf4j = explicit(text, 'slf4j-api', { 'slf4j.version', 'slf4j-api.version' }) or ship and ship.slf4j
  local logback_v = explicit(text, 'logback-classic', { 'logback.version' }) or ship and ship.logback
  local log4j_v = explicit(text, 'log4j-core', { 'log4j2.version', 'log4j.version' }) or ship and ship.log4j2

  local boot_ge = function(major, mn)
    return boot ~= nil and (boot > major or boot == major and (parsed and parsed.minor or 0) >= mn)
  end

  local facts = {
    root = root,
    stamp = p.stamp,
    spring = spring,
    boot = boot,
    boot_minor = parsed and parsed.minor,
    java = version.java(p.java_version),
    jakarta = p.versions.jakarta,
    web = web_stack(text),
    lombok = p.uses.lombok == true,
    tracing = text:find('micrometer-tracing', 1, true) ~= nil
      or text:find('opentelemetry', 1, true) ~= nil
      or text:find('brave', 1, true) ~= nil,
    slf4j = has_slf4j and minor(slf4j) or nil,
    has_slf4j = has_slf4j,
    backend = log4j2 and 'log4j2' or logback and 'logback' or nil,
    logback = logback and minor(logback_v) or nil,
    log4j2 = log4j2 and log4j_v or nil,
    structured = boot_ge(3, 4),
    disruptor = text:find('disruptor', 1, true) ~= nil,
  }

  facts.fluent = facts.slf4j ~= nil and version.parse(facts.slf4j).major >= 2
  cache[root] = facts

  return facts
end

---Whether the Log4j2 of the facts names its settings the way 2.10 and later do.
---@param facts java-tools.logging.Facts
---@return boolean
function M.modern_log4j2(facts)
  return not facts.log4j2 or version.compare(facts.log4j2, '2.10') >= 0
end

return M
