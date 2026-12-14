---@mod java-tools.tools.maven.audit.report the vulnerabilities of a whole project
---
---@brief [[
---Collects the findings of every build file of a project, transitive artifacts included
---once the dependency tree has been resolved (it runs when it has not), and lists them in
---the quickfix window, most severe first. `:Java deps audit` runs it.
---@brief ]]

local analysis = require('java-tools.tools.maven.conflicts.analysis')
local audit = require('java-tools.tools.maven.audit')
local bom = require('java-tools.tools.maven.audit.bom')
local edit = require('java-tools.tools.maven.edit')
local osv = require('java-tools.tools.maven.audit.osv')
local sites = require('java-tools.tools.maven.audit.sites')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.AuditFinding
---@field path string Build file the finding belongs to.
---@field site java-tools.AuditSite
---@field vuln java-tools.Vuln
---@field safe string|nil

---A server context for a build file that may not be open.
---@param p java-tools.Project
---@param path string
---@return java-tools.server.Ctx
local function ctx_of(p, path)
  local lines = edit.lines(path)

  return {
    buf = vim.fn.bufnr(path),
    path = path,
    root = p.root,
    lines = lines,
    text = table.concat(lines, '\n'),
    filetype = '',
  } --[[@as java-tools.server.Ctx]]
end

---Every finding of a project, most severe first.
---@param p java-tools.Project
---@param cb fun(findings: java-tools.AuditFinding[]|nil, err: string|nil, checked: integer|nil)
function M.collect(p, cb)
  analysis.ready(p, function()
    local ctxs, boms, seen = {}, {}, {}

    for _, path in ipairs(p.build_files) do
      local ctx = ctx_of(p, path)

      if sites.kind(ctx) then
        table.insert(ctxs, ctx)

        for _, b in ipairs(sites.boms(ctx, p)) do
          if not seen[osv.key(b)] then
            seen[osv.key(b)] = true
            table.insert(boms, b)
          end
        end
      end
    end

    bom.managed(boms, function(managed)
      local lists, coords = {}, {}

      for i, ctx in ipairs(ctxs) do
        lists[i] = sites.of(ctx, p, managed or {})
        vim.list_extend(coords, audit.coordinates(lists[i]))
      end

      osv.resolve(coords, function(results, err)
        if not results then
          return cb(nil, err)
        end

        local out = {}

        for i, ctx in ipairs(ctxs) do
          for _, f in ipairs(audit.findings(lists[i], results)) do
            table.insert(out, { path = ctx.path, site = f.site, vuln = f.vuln, safe = f.safe })
          end
        end

        table.sort(out, function(x, y)
          if (x.vuln.score or 0) ~= (y.vuln.score or 0) then
            return (x.vuln.score or 0) > (y.vuln.score or 0)
          end

          return x.path .. x.vuln.id < y.path .. y.vuln.id
        end)

        cb(out, nil, #coords)
      end)
    end)
  end)
end

---A quickfix entry of a finding.
---@param f java-tools.AuditFinding
---@return table
local function item(f)
  local site = f.site
  local own = { g = site.g, a = site.a, current = site.current }
  local text = ('[%s] %s:%s:%s  %s'):format(f.vuln.level, site.g, site.a, site.current, audit.message(own, f.vuln))

  return {
    filename = f.path,
    lnum = site.range.start.line + 1,
    col = site.range.start.character + 1,
    type = (f.vuln.level == 'critical' or f.vuln.level == 'high') and 'W' or 'I',
    text = text .. (site.via and (' (through ' .. site.via .. ')') or '') .. (f.safe and (', safe: ' .. f.safe) or ''),
  }
end

---Lists the findings of the project of the current buffer in the quickfix window.
function M.open()
  if not audit.enabled() then
    return util.warn('The audit is off: set tools.maven.audit = true')
  end

  local p = require('java-tools.core.project').of()

  if p.build == 'none' then
    return util.warn('No Maven or Gradle build here')
  end

  util.notify('Checking dependencies against OSV')

  M.collect(p, function(findings, err, checked)
    if not findings then
      return util.error('Could not reach OSV: ' .. (err or 'no answer'))
    end

    if #findings == 0 then
      return util.notify(('No known vulnerabilities in %d artifacts'):format(checked or 0))
    end

    vim.fn.setqflist({}, ' ', { title = 'Dependency vulnerabilities', items = vim.tbl_map(item, findings) })
    vim.cmd('botright copen')
  end)
end

return M
