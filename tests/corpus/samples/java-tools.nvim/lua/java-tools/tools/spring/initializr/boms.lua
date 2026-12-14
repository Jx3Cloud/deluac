---@mod java-tools.tools.spring.initializr.boms BOMs that follow Spring Boot
---
---@brief [[
---Spring Cloud, Spring Modulith, Spring AI and other BOMs each support a range of
---Spring Boot versions. The ranges come from start.spring.io (`/actuator/info`),
---cached for a day, so new release trains need no plugin update. Release trains the
---service no longer lists come from Spring Cloud's own support table.
---@brief ]]

local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

local TTL = 24 * 3600
local FILE = vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'bom-ranges.json')

-- Spring Cloud release trains from before the ones start.spring.io lists today.
-- https://spring.io/projects/spring-cloud
local PAST = {
  ['spring-cloud'] = {
    ['2020.0'] = '>=2.4.0 and <2.6.0',
    ['2021.0'] = '>=2.6.0 and <3.0.0',
    ['2022.0'] = '>=3.0.0 and <3.2.0',
    ['2023.0'] = '>=3.2.0 and <3.4.0',
    ['2024.0'] = '>=3.4.0 and <3.5.0',
    ['2025.0'] = '>=3.5.0 and <4.0.0',
  },
}

-- Names people read, by BOM id.
local NAMES = {
  ['spring-cloud'] = 'Spring Cloud',
  ['spring-modulith'] = 'Spring Modulith',
  ['spring-ai'] = 'Spring AI',
  ['spring-grpc'] = 'Spring gRPC',
  ['spring-shell'] = 'Spring Shell',
}

local refreshing = false

---The ranges start.spring.io knows, from the cache. Refreshes it in the background
---when it is older than a day, so a build file check never waits on the network.
---@return table<string, table<string, string>> by BOM id, then BOM version
function M.ranges()
  local cached = util.json(util.read_file(FILE))
  local mtime = util.mtime(FILE)

  if not refreshing and (not mtime or os.time() - mtime > TTL) then
    refreshing = true
    local url = require('java-tools.tools.spring.initializr.metadata').url() .. '/actuator/info'

    util.http(url, function(body)
      refreshing = false
      local info = util.json(body)

      if info and info['bom-ranges'] then
        pcall(util.write_file, FILE, vim.json.encode(info['bom-ranges']))
      end
    end)
  end

  return cached or {}
end

---The Spring Boot range a BOM version supports, as a requirement for
---|java-tools.version.match|. An exact listing wins, then its release train.
---@param ranges table<string, table<string, string>>
---@param id string
---@param v string
---@return string|nil
function M.range_of(ranges, id, v)
  local listed = ranges[id] or {}
  local train = v:match('^(%d+%.%d+)')
  local range = listed[v]

  if not range then
    for known, r in pairs(listed) do
      if known:match('^(%d+%.%d+)') == train then
        range = r
        break
      end
    end
  end

  range = range or (PAST[id] or {})[train]

  return range and (range:gsub('^Spring Boot%s*', ''))
end

---The newest listed BOM version that supports a Spring Boot version.
---@param ranges table<string, table<string, string>>
---@param id string
---@param boot string
---@return string|nil
function M.fitting(ranges, id, boot)
  local best

  for v, r in pairs(ranges[id] or {}) do
    if version.match(boot, (r:gsub('^Spring Boot%s*', ''))) and (not best or version.compare(v, best) > 0) then
      best = v
    end
  end

  return best
end

---Versions of BOMs a build declares, by BOM id: `<spring-cloud.version>`,
---`springCloudVersion`, a catalog entry, or the BOM coordinates themselves.
---@param text string all build files
---@param ids string[]
---@return table<string, string>
function M.declared(text, ids)
  local out = {}

  for _, id in ipairs(ids) do
    local p = util.pesc(id)
    local camel = util.pesc((id:gsub('%-(%l)', string.upper)))
    local v = text:match('<' .. p .. '%.version>%s*([^<%s]+)')
      or text:match(camel .. 'Version[%s=:,"\'(]+([%w.%-]+)')
      or text:match('\n%s*' .. p .. '%s*=%s*"([%w.%-]+)"')
      or text:match(p .. '%-dependencies:([%w.%-]+)')
      or text:match(p .. '%-bom:([%w.%-]+)')
      or text:match('<artifactId>' .. p .. '%-dependencies</artifactId>%s*<version>([^<]+)</version>')
      or text:match('<artifactId>' .. p .. '%-bom</artifactId>%s*<version>([^<]+)</version>')

    if v and v:match('^%d') then
      out[id] = v
    end
  end

  return out
end

---Findings for BOMs that don't support the project's Spring Boot version.
---@param p java-tools.Project
---@return { message: string, needle: string, severity: integer }[]
function M.check(p)
  local out = {}

  if not p.spring_boot then
    return out
  end

  local ranges = M.ranges()
  local ids = vim.tbl_keys(vim.tbl_extend('keep', vim.deepcopy(ranges), PAST, NAMES))

  for id, v in pairs(M.declared(p.text, ids)) do
    local range = M.range_of(ranges, id, v)

    if range and not version.match(p.spring_boot, range) then
      local fit = M.fitting(ranges, id, p.spring_boot)
      local name = NAMES[id] or id

      table.insert(out, {
        message = ('%s %s supports Spring Boot %s, the project uses %s.%s'):format(
          name,
          v,
          range,
          p.spring_boot,
          fit and (' Use ' .. fit .. '.') or ''
        ),
        needle = v,
        severity = vim.lsp.protocol.DiagnosticSeverity.Error,
      })
    end
  end

  return out
end

return M
