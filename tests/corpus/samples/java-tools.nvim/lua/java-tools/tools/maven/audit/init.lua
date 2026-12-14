---@mod java-tools.tools.maven.audit dependency vulnerabilities
---
---@brief [[
---Checks every dependency and plugin of a build file against the OSV vulnerability
---database (https://osv.dev), and shows what it finds next to the other hints of the file:
---
---  - a diagnostic per advisory on the line where the version is written, or on the
---    dependency when a BOM picks the version, or on the dependency that pulls a
---    transitive artifact in (once the dependency tree has been resolved)
---  - critical and high severity (CVSS 7.0 and up) is a warning, the rest is information
---  - a code action that upgrades to the first fixed release without a known
---    vulnerability, in the file where the version lives (property, catalog, variable), or
---    that pins it through the conflict fixes when no version is written there
---
---Only `group:artifact` and a version go to OSV, see |java-tools.tools.maven.audit.osv|.
---Turn it off with `tools.maven.audit = false`. `:Java deps audit` lists the findings of
---the whole project.
---@brief ]]

local bom = require('java-tools.tools.maven.audit.bom')
local complete = require('java-tools.tools.maven.complete')
local osv = require('java-tools.tools.maven.audit.osv')
local sites = require('java-tools.tools.maven.audit.sites')

local M = {}

M.ADVISORY = 'https://osv.dev/vulnerability/'

---Whether the audit is on, `tools.maven.audit` in the config.
---@return boolean
function M.enabled()
  return require('java-tools.config.internal').tool('maven').audit ~= false
end

---The text that names an advisory: `CVE-2022-25857 (GHSA-3mc7-4q67-w48m)`.
---@param vuln java-tools.Vuln
---@return string
function M.label(vuln)
  return vuln.cve and vuln.cve ~= vuln.id and ('%s (%s)'):format(vuln.cve, vuln.id) or vuln.id
end

---The one line description of a finding.
---@param site java-tools.AuditSite
---@param vuln java-tools.Vuln
---@return string
function M.message(site, vuln)
  local out = M.label(vuln)

  if site.via then
    out = ('%s:%s:%s, %s'):format(site.g, site.a, site.current, out)
  end

  if vuln.summary ~= '' then
    out = out .. ': ' .. vuln.summary
  end

  return vuln.fixed and (out .. ', fixed in ' .. vuln.fixed) or out
end

---The sites of a file with the advisories that affect them.
---@param list java-tools.AuditSite[]
---@param results table<string, java-tools.AuditResult>
---@return { site: java-tools.AuditSite, vuln: java-tools.Vuln, safe: string|nil }[]
function M.findings(list, results)
  local out = {}

  for _, site in ipairs(list) do
    local result = results[osv.key { g = site.g, a = site.a, v = site.current }]

    for _, vuln in ipairs(result and result.vulns or {}) do
      table.insert(out, { site = site, vuln = vuln, safe = result.safe })
    end
  end

  return out
end

---Sites to check in a file and the coordinates to ask OSV about.
---@param list java-tools.AuditSite[]
---@return java-tools.Coordinate[]
function M.coordinates(list)
  return vim.tbl_map(function(site)
    return { g = site.g, a = site.a, v = site.current }
  end, list)
end

---Diagnostics for the advisories that affect a build file. Answers from the cache and
---fetches the rest in the background, then diagnoses the buffer again.
---@param ctx java-tools.server.Ctx
---@param p java-tools.Project
---@return lsp.Diagnostic[]
function M.diagnostics(ctx, p)
  if not (M.enabled() and sites.kind(ctx)) then
    return {}
  end

  local again = complete.rediagnose(ctx.buf)
  local list = sites.of(ctx, p, bom.peek(sites.boms(ctx, p), again))
  local severity = vim.lsp.protocol.DiagnosticSeverity
  local out = {}

  for _, f in ipairs(M.findings(list, osv.peek(M.coordinates(list), again))) do
    local serious = f.vuln.level == 'critical' or f.vuln.level == 'high'

    table.insert(out, {
      range = f.site.range,
      severity = serious and severity.Warning or severity.Information,
      source = 'java-tools',
      code = f.vuln.id,
      codeDescription = { href = M.ADVISORY .. f.vuln.id },
      message = M.message(f.site, f.vuln),
      data = {
        g = f.site.g,
        a = f.site.a,
        v = f.site.current,
        latest = f.safe,
        target = f.site.target,
        pin = f.site.pin or f.site.via ~= nil,
      },
    })
  end

  return out
end

---Code actions that fix the advisories under the range, one per artifact.
---@param ctx java-tools.server.Ctx
---@param p java-tools.Project
---@param range lsp.Range
---@return lsp.CodeAction[]
function M.code_actions(ctx, p, range)
  local out, seen = {}, {}

  for _, d in ipairs(M.diagnostics(ctx, p)) do
    local key = ('%s:%s:%s@%d'):format(d.data.g, d.data.a, d.data.v, d.range.start.line)
    local touched = d.range.start.line <= range['end'].line and d.range['end'].line >= range.start.line

    if touched and d.data.latest and not seen[key] then
      seen[key] = true

      local title = ('%s %s to %s, which has no known vulnerability'):format(
        d.data.pin and 'Pin' or 'Upgrade',
        d.data.a,
        d.data.latest
      )

      if d.data.pin then
        table.insert(out, {
          title = title,
          kind = 'quickfix',
          diagnostics = { d },
          command = {
            title = 'pin',
            command = 'java-tools.deps.pin',
            arguments = { ctx.path, d.data.g, d.data.a, d.data.latest },
          },
        })
      else
        table.insert(out, {
          title = title,
          kind = 'quickfix',
          diagnostics = { d },
          edit = complete.bump_edit(ctx, d),
        })
      end
    end
  end

  return out
end

return M
