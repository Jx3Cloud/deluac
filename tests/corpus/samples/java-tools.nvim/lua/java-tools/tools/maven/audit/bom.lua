---@mod java-tools.tools.maven.audit.bom versions a BOM manages
---
---@brief [[
---Reads the versions a bill of materials manages, Spring Boot's `spring-boot-dependencies`
---or any BOM a build imports, with the BOMs it imports in turn. A dependency written
---without a version gets the one its BOM picks, and the audit checks that one.
---
---Answers are cached on disk for good, a released BOM never changes. Lookups never wait on
---the network: |peek| returns what is cached and fetches the rest in the background.
---@brief ]]

local cache = require('java-tools.tools.maven.central.cache')
local central = require('java-tools.tools.maven.central')
local pom = require('java-tools.tools.maven.pom')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

local FOREVER = 3650 * cache.DAY
local MAX_DEPTH = 3

---The BOM Spring Boot ships.
---@param boot string Spring Boot version
---@return java-tools.Coordinate
function M.spring_boot(boot)
  return { g = 'org.springframework.boot', a = 'spring-boot-dependencies', v = boot }
end

---@param bom java-tools.Coordinate
---@return string
local function key_of(bom)
  return 'bom-' .. bom.g .. ':' .. bom.a .. ':' .. bom.v
end

---@param bom java-tools.Coordinate
---@return boolean
local function plain(bom)
  return bom.g:match('^[%w._-]+$') ~= nil and bom.a:match('^[%w._-]+$') ~= nil and version.safe(bom.v)
end

---Versions of a BOM's own entries, and the BOMs it imports.
---@param text string
---@return table<string, string> managed, java-tools.Coordinate[] imports
local function read(text)
  local info = pom.read(text)
  local managed, imports = {}, {}

  for _, d in ipairs(info.deps) do
    local v = pom.resolve(info, d.v)

    if d.managed and v and not v:find('${', 1, true) then
      if d.scope == 'import' then
        table.insert(imports, { g = d.g, a = d.a, v = v })
      else
        managed[d.g .. ':' .. d.a] = managed[d.g .. ':' .. d.a] or v
      end
    end
  end

  return managed, imports
end

---Versions a BOM manages, from the cache or fetched with the BOMs it imports.
---@param bom java-tools.Coordinate
---@param depth integer
---@param cb fun(managed: table<string, string>|nil, err: string|nil)
local function load(bom, depth, cb)
  local hit = cache.cached(key_of(bom), FOREVER)

  if hit then
    return cb(hit)
  end

  if not plain(bom) then
    return cb(nil, 'not a coordinate')
  end

  local url = ('%s%s/%s/%s/%s-%s.pom'):format(central.REPO, bom.g:gsub('%.', '/'), bom.a, bom.v, bom.a, bom.v)

  util.http(url, function(body, err)
    if not body then
      return cb(nil, err)
    end

    local managed, imports = read(body)
    local jobs = {}

    for _, imported in ipairs(depth < MAX_DEPTH and imports or {}) do
      table.insert(jobs, function(done)
        load(imported, depth + 1, function(inner)
          for id, v in pairs(inner or {}) do
            managed[id] = managed[id] or v
          end

          done()
        end)
      end)
    end

    central.parallel(jobs, 4, function()
      cache.store(key_of(bom), managed)
      cb(managed)
    end)
  end)
end

---The versions the BOMs manage, merged, with the first BOM winning. Calls back once all are read.
---@param boms java-tools.Coordinate[]
---@param cb fun(managed: table<string, string>|nil, err: string|nil)
function M.managed(boms, cb)
  local results, jobs, first_err = {}, {}, nil

  for i, bom in ipairs(boms) do
    table.insert(jobs, function(done)
      load(bom, 1, function(managed, err)
        results[i] = managed
        first_err = first_err or err
        done()
      end)
    end)
  end

  central.parallel(jobs, 4, function()
    local merged = {}

    for i = 1, #boms do
      for id, v in pairs(results[i] or {}) do
        merged[id] = merged[id] or v
      end
    end

    cb(not first_err and merged or nil, first_err)
  end)
end

---What is cached of the versions the BOMs manage, right away. Fetches the rest in the
---background and runs `again` when it arrives.
---@param boms java-tools.Coordinate[]
---@param again fun()
---@return table<string, string>
function M.peek(boms, again)
  local merged, missing = {}, {}

  for _, bom in ipairs(boms) do
    local hit = cache.cached(key_of(bom), FOREVER)

    if hit then
      for id, v in pairs(hit) do
        merged[id] = merged[id] or v
      end
    elseif cache.claim(key_of(bom)) then
      table.insert(missing, bom)
    end
  end

  for _, bom in ipairs(missing) do
    load(bom, 1, function(_, err)
      cache.release(key_of(bom), err)
      again()
    end)
  end

  return merged
end

return M
