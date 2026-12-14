---@mod java-tools.tools.maven.licenses licenses of the dependencies
---
---@brief [[
---A report of the licenses of everything the build resolves, Maven or Gradle: each
---artifact's license comes from its POM (following `<parent>`), is mapped to an SPDX id
---when the name is a known one, and the artifacts are grouped by license. Licenses on the
---deny list are flagged and listed first:
---
---  tools = { maven = { licenses = { deny = { 'GPL-3.0', 'AGPL-3.0' } } } }
---
---An id matches its `-only` and `-or-later` forms. A license the POM names in words this
---does not know is matched by its name as written, and one with no license at all is
---listed as unknown. `:Java deps licenses` opens the report.
---@brief ]]

local analysis = require('java-tools.tools.maven.conflicts.analysis')
local central = require('java-tools.tools.maven.central')
local pom = require('java-tools.tools.maven.licenses.pom')
local spdx = require('java-tools.tools.maven.licenses.spdx')
local util = require('java-tools.core.util')

local M = {}

M.UNKNOWN = 'Unknown'

---@class java-tools.LicenseGroup
---@field license string SPDX id, or the name as written.
---@field denied boolean
---@field artifacts string[] `group:artifact:version`

---Whether a license is on the deny list, by id or by name.
---@param id string
---@param deny string[]
---@return boolean
function M.is_denied(id, deny)
  for _, entry in ipairs(deny) do
    if spdx.same(id, entry) then
      return true
    end
  end

  return false
end

---Groups artifacts by license, the denied ones first, then the biggest groups.
---@param licenses table<string, string[]> license ids of each `group:artifact:version`
---@param deny string[]
---@return java-tools.LicenseGroup[]
function M.group(licenses, deny)
  local by_license = {} ---@type table<string, java-tools.LicenseGroup>

  for artifact, ids in pairs(licenses) do
    for _, id in ipairs(#ids > 0 and ids or { M.UNKNOWN }) do
      by_license[id] = by_license[id] or { license = id, denied = M.is_denied(id, deny), artifacts = {} }
      table.insert(by_license[id].artifacts, artifact)
    end
  end

  local out = vim.tbl_values(by_license)

  for _, group in ipairs(out) do
    table.sort(group.artifacts)
  end

  table.sort(out, function(x, y)
    if x.denied ~= y.denied then
      return x.denied
    elseif (x.license == M.UNKNOWN) ~= (y.license == M.UNKNOWN) then
      return y.license == M.UNKNOWN
    elseif #x.artifacts ~= #y.artifacts then
      return #x.artifacts > #y.artifacts
    end

    return x.license < y.license
  end)

  return out
end

---The license ids of the artifacts, read from their POMs in parallel.
---@param resolved java-tools.Resolved[]
---@param cb fun(licenses: table<string, string[]>)
local function read_licenses(resolved, cb)
  local licenses, jobs, seen = {}, {}, {}

  for _, r in ipairs(resolved) do
    local key = ('%s:%s:%s'):format(r.g, r.a, r.v)

    if not seen[key] then
      seen[key] = true
      licenses[key] = {}

      table.insert(jobs, function(done)
        pom.of(r, function(found)
          for _, l in ipairs(found or {}) do
            local id = spdx.id(l.name, l.url) or vim.trim(l.name)

            if not vim.list_contains(licenses[key], id) then
              table.insert(licenses[key], id)
            end
          end

          done()
        end)
      end)
    end
  end

  central.parallel(jobs, 6, function()
    cb(licenses)
  end)
end

---The license groups of everything a project resolves.
---@param p java-tools.Project
---@param deny string[]
---@param cb fun(groups: java-tools.LicenseGroup[]|nil, err: string|nil)
function M.collect(p, deny, cb)
  analysis.ready(p, function(resolved, err)
    if not resolved then
      return cb(nil, err)
    end

    read_licenses(resolved, function(licenses)
      cb(M.group(licenses, deny))
    end)
  end)
end

---The report as markdown lines.
---@param name string project name
---@param groups java-tools.LicenseGroup[]
---@return string[]
function M.render(name, groups)
  local total, denied = 0, 0
  local body = {}

  for _, g in ipairs(groups) do
    total = total + #g.artifacts
    denied = denied + (g.denied and #g.artifacts or 0)
    table.insert(body, ('## %s (%d)%s'):format(g.license, #g.artifacts, g.denied and '  NOT ALLOWED' or ''))

    for _, artifact in ipairs(g.artifacts) do
      table.insert(body, '- ' .. artifact)
    end

    table.insert(body, '')
  end

  local head = { ('# Licenses of %s'):format(name), '' }

  if denied > 0 then
    table.insert(head, ('%d artifact%s under a license that is not allowed.'):format(denied, denied == 1 and '' or 's'))
    table.insert(head, '')
  end

  return vim.list_extend(head, body)
end

---Opens the license report of the project of the current buffer.
function M.open()
  local p = require('java-tools.core.project').of()

  if p.build == 'none' then
    return util.warn('No Maven or Gradle build here')
  end

  local config = require('java-tools.config.internal').tool('maven')

  util.notify('Reading the licenses of the resolved dependencies')

  M.collect(p, (config.licenses or {}).deny or {}, function(groups, err)
    if not groups then
      return util.error('Could not resolve the dependencies:\n' .. (err or ''))
    end

    util.scratch('java-tools://licenses/' .. vim.fs.basename(p.root), M.render(vim.fs.basename(p.root), groups), {
      filetype = 'markdown',
    })
  end)
end

return M
