---@mod java-tools.tools.maven.audit.advisory what an OSV advisory says about a version
---
---@brief [[
---Reduces an OSV advisory to what the audit shows, finds the release that fixes it for a
---given version, and lists the releases worth checking for one without a vulnerability.
---@brief ]]

local cvss = require('java-tools.tools.maven.audit.cvss')
local version = require('java-tools.core.version')

local M = {}

local MAX_CANDIDATES = 60

local LEVELS = { CRITICAL = 'critical', HIGH = 'high', MODERATE = 'medium', MEDIUM = 'medium', LOW = 'low' }

---Reduces an OSV advisory to what the audit shows, so the cache stays small.
---@param raw table
---@return table
function M.summarize(raw)
  local rec = { id = raw.id, summary = raw.summary or '', fixes = {} }

  for _, alias in ipairs(raw.aliases or {}) do
    if alias:match('^CVE%-') then
      rec.cve = rec.cve or alias
    end
  end

  if raw.id:match('^CVE%-') then
    rec.cve = raw.id
  end

  for _, s in ipairs(raw.severity or {}) do
    rec.score = rec.score or cvss.score(s.score or '')
  end

  if rec.score then
    rec.level = cvss.level(rec.score)
  else
    rec.level = LEVELS[tostring((raw.database_specific or {}).severity):upper()] or 'unknown'
  end

  for _, affected in ipairs(raw.affected or {}) do
    local name = (affected.package or {}).name

    for _, range in ipairs(affected.ranges or {}) do
      if name and range.type ~= 'GIT' then
        rec.fixes[name] = rec.fixes[name] or {}
        table.insert(rec.fixes[name], range.events or {})
      end
    end
  end

  return rec
end

---The release that fixes an advisory for `v`: the end of the range `v` is in, or the lowest
---fix above `v` when no range says.
---@param rec table from |summarize|
---@param name string `group:artifact`
---@param v string
---@return string|nil
function M.fixed_for(rec, name, v)
  local best, any

  for _, events in ipairs(rec.fixes[name] or {}) do
    local introduced = '0'

    for _, e in ipairs(events) do
      introduced = e.introduced or introduced

      if e.fixed and version.compare(e.fixed, v) > 0 then
        local inside = version.compare(v, introduced) >= 0

        if inside and (not best or version.compare(e.fixed, best) < 0) then
          best = e.fixed
        end

        if not any or version.compare(e.fixed, any) < 0 then
          any = e.fixed
        end
      end
    end
  end

  return best or any
end

---Releases above `v` that fix some advisory of the artifact, oldest first.
---@param recs table[]
---@param name string
---@param v string
---@return string[]
function M.candidates(recs, name, v)
  local seen, out = {}, {}

  for _, rec in ipairs(recs) do
    for _, events in ipairs(rec.fixes[name] or {}) do
      for _, e in ipairs(events) do
        local f = e.fixed

        if f and not seen[f] and version.safe(f) and version.compare(f, v) > 0 then
          seen[f] = true

          if version.is_prerelease(v) or not version.is_prerelease(f) then
            table.insert(out, f)
          end
        end
      end
    end
  end

  table.sort(out, function(x, y)
    return version.compare(x, y) < 0
  end)

  return vim.list_slice(out, 1, MAX_CANDIDATES)
end

---The advisories of a coordinate as findings, most severe first.
---@param c java-tools.Coordinate
---@param ids string[]
---@param recs table<string, table>
---@return java-tools.Vuln[]
function M.vulns_of(c, ids, recs)
  local name = c.g .. ':' .. c.a
  local out = {}

  for _, id in ipairs(ids) do
    local rec = recs[id] or { id = id, summary = '', level = 'unknown', fixes = {} }

    table.insert(out, {
      id = rec.id,
      cve = rec.cve,
      summary = rec.summary,
      score = rec.score,
      level = rec.level,
      fixed = M.fixed_for(rec, name, c.v),
    })
  end

  table.sort(out, function(x, y)
    if (x.score or 0) ~= (y.score or 0) then
      return (x.score or 0) > (y.score or 0)
    end

    return x.id < y.id
  end)

  return out
end

return M
