---@mod java-tools.tools.maven.audit.osv known vulnerabilities from OSV
---
---@brief [[
---Asks https://osv.dev which advisories affect a Maven artifact version, and which release
---is the first one that fixes them without being vulnerable itself.
---
---Only the coordinates are sent: `group:artifact` and a version, in `POST /v1/querybatch`,
---and an advisory id to `GET /v1/vulns/{id}` for its details. Nothing of the project goes
---along.
---
---Answers are cached on disk for a day and never waited for: |peek| returns what is cached
---and fetches the rest in the background. A failed request is not repeated for a few
---minutes, so a network that is down costs one request, not one per keystroke.
---@brief ]]

local cache = require('java-tools.tools.maven.central.cache')
local central = require('java-tools.tools.maven.central')
local advisory = require('java-tools.tools.maven.audit.advisory')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

M.API = 'https://api.osv.dev/v1/'

local BATCH = 200
local DETAILS_TTL = 7 * cache.DAY

---@class java-tools.Coordinate
---@field g string
---@field a string
---@field v string

---@class java-tools.Vuln
---@field id string Advisory id, usually `GHSA-...`.
---@field cve string|nil
---@field summary string
---@field score number|nil CVSS base score.
---@field level 'critical'|'high'|'medium'|'low'|'unknown'
---@field fixed string|nil First release of the affected line that fixes it.

---@class java-tools.AuditResult
---@field vulns java-tools.Vuln[] Most severe first.
---@field safe string|nil First fixed release that has no known vulnerability.

---@param c java-tools.Coordinate
---@return string
function M.key(c)
  return c.g .. ':' .. c.a .. ':' .. c.v
end

---@param c java-tools.Coordinate
---@return string
local function result_key(c)
  return 'osv-result-' .. M.key(c)
end

---Whether the pieces of a coordinate are plain enough to send and to cache under.
---@param c java-tools.Coordinate
---@return boolean
local function sendable(c)
  return c.g:match('^[%w._-]+$') ~= nil and c.a:match('^[%w._-]+$') ~= nil and version.safe(c.v)
end

---Asks which advisories affect each coordinate, in as few requests as possible.
---@param coords java-tools.Coordinate[]
---@param cb fun(ids: table<string, string[]>|nil, err: string|nil) advisory ids by coordinate key
local function query(coords, cb)
  local ids, jobs, first_err = {}, {}, nil

  for i = 1, #coords, BATCH do
    local chunk = vim.list_slice(coords, i, i + BATCH - 1)
    local queries = vim.tbl_map(function(c)
      return { package = { ecosystem = 'Maven', name = c.g .. ':' .. c.a }, version = c.v }
    end, chunk)

    table.insert(jobs, function(done)
      util.http(M.API .. 'querybatch', function(body, err)
        local data = util.json(body)

        if err or not (data and data.results) then
          first_err = first_err or err or 'OSV sent no results'
          return done()
        end

        for j, c in ipairs(chunk) do
          ids[M.key(c)] = vim.tbl_map(function(v)
            return v.id
          end, (data.results[j] or {}).vulns or {})
        end

        done()
      end, {
        method = 'POST',
        data = vim.json.encode { queries = queries },
        headers = { ['Content-Type'] = 'application/json' },
      })
    end)
  end

  central.parallel(jobs, 2, function()
    cb(not first_err and ids or nil, first_err)
  end)
end

---Advisory details by id, from the cache or from OSV. Calls back with every record it got.
---@param ids string[]
---@param cb fun(recs: table<string, table>)
local function details(ids, cb)
  local recs, jobs = {}, {}

  for _, id in ipairs(ids) do
    local hit = cache.cached('osv-vuln-' .. id, DETAILS_TTL)

    if hit then
      recs[id] = hit
    elseif id:match('^[%w._:-]+$') then
      table.insert(jobs, function(done)
        util.http(M.API .. 'vulns/' .. id, function(body)
          local raw = util.json(body)

          if raw and raw.id then
            recs[id] = advisory.summarize(raw)
            cache.store('osv-vuln-' .. id, recs[id])
          end

          done()
        end)
      end)
    end
  end

  central.parallel(jobs, 6, function()
    cb(recs)
  end)
end

---Finds the first fixed release of each coordinate that no advisory affects.
---@param pending { c: java-tools.Coordinate, versions: string[] }[]
---@param cb fun(safe: table<string, string>|nil, err: string|nil) release by coordinate key
local function safest(pending, cb)
  local probes = {}

  for _, p in ipairs(pending) do
    for _, v in ipairs(p.versions) do
      local probe = { g = p.c.g, a = p.c.a, v = v }
      table.insert(probes, probe)
    end
  end

  query(probes, function(ids, err)
    if not ids then
      return cb(nil, err)
    end

    local safe = {}

    for _, p in ipairs(pending) do
      for _, v in ipairs(p.versions) do
        local key = M.key { g = p.c.g, a = p.c.a, v = v }

        if not safe[M.key(p.c)] and #ids[key] == 0 then
          safe[M.key(p.c)] = v
        end
      end
    end

    cb(safe)
  end)
end

---Fetches and caches what OSV knows about coordinates, in one batch.
---@param coords java-tools.Coordinate[]
---@param cb fun(err: string|nil)
function M.fetch(coords, cb)
  coords = vim.tbl_filter(sendable, coords)

  local function finish(err)
    for _, c in ipairs(coords) do
      cache.release(result_key(c), err)
    end

    cb(err)
  end

  query(coords, function(ids, err)
    if not ids then
      return finish(err)
    end

    local all = {}

    for _, list in pairs(ids) do
      vim.list_extend(all, list)
    end

    details(all, function(recs)
      local results, pending = {}, {}

      for _, c in ipairs(coords) do
        local found = ids[M.key(c)]
        local list = {}

        for _, id in ipairs(found) do
          table.insert(list, recs[id] or { fixes = {} })
        end

        results[M.key(c)] = { vulns = advisory.vulns_of(c, found, recs) }

        if #found > 0 then
          table.insert(pending, { c = c, versions = advisory.candidates(list, c.g .. ':' .. c.a, c.v) })
        end
      end

      safest(pending, function(safe, safe_err)
        if not safe then
          return finish(safe_err)
        end

        for _, c in ipairs(coords) do
          results[M.key(c)].safe = safe[M.key(c)]
          cache.store(result_key(c), results[M.key(c)])
        end

        finish()
      end)
    end)
  end)
end

---Cached answers for coordinates, by coordinate key. Missing ones are fetched in the
---background and `again` runs when they arrive, or when the attempt failed.
---@param coords java-tools.Coordinate[]
---@param again? fun()
---@return table<string, java-tools.AuditResult>
function M.peek(coords, again)
  local out, missing, seen = {}, {}, {}

  for _, c in ipairs(coords) do
    local key = M.key(c)

    if not seen[key] then
      seen[key] = true

      local hit = cache.cached(result_key(c), cache.DAY)

      if hit then
        out[key] = hit
      elseif sendable(c) and cache.claim(result_key(c)) then
        table.insert(missing, c)
      end
    end
  end

  if #missing > 0 then
    M.fetch(missing, function()
      if again then
        again()
      end
    end)
  end

  return out
end

---Answers for coordinates, fetching what is missing and waiting for it.
---@param coords java-tools.Coordinate[]
---@param cb fun(results: table<string, java-tools.AuditResult>|nil, err: string|nil)
function M.resolve(coords, cb)
  local out, missing = {}, {}

  for _, c in ipairs(coords) do
    local hit = cache.cached(result_key(c), cache.DAY)

    if hit then
      out[M.key(c)] = hit
    elseif sendable(c) then
      table.insert(missing, c)
    end
  end

  if #missing == 0 then
    return cb(out)
  end

  M.fetch(missing, function(err)
    if err then
      return cb(nil, err)
    end

    for _, c in ipairs(missing) do
      out[M.key(c)] = cache.cached(result_key(c), cache.DAY)
    end

    cb(out)
  end)
end

return M
