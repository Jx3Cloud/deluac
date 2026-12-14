---@mod java-tools.tools.maven.audit.sites what a build file declares to check
---
---@brief [[
---Finds the artifacts of a build file the audit checks, each with the version it resolves
---to and the place that version is written, the same places the upgrade hints use:
---
---  pom.xml     a literal version, a `${property}`, the version of the same artifact in
---              `<dependencyManagement>`, or the one a BOM picks
---  Gradle      an inline version, a `val` or `ext` variable, a catalog entry, or the
---              version the Spring Boot BOM or a `platform(...)` picks
---  transitive  artifacts the resolved tree pulls in, shown on the dependency that pulls them
---
---An artifact whose version is not written anywhere in the file has no `target`: a fix pins
---it instead of editing a version.
---@brief ]]

local conflicts = require('java-tools.tools.maven.conflicts')
local analysis = require('java-tools.tools.maven.conflicts.analysis')
local bom = require('java-tools.tools.maven.audit.bom')
local pom = require('java-tools.tools.maven.pom')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

---@class java-tools.AuditSite : java-tools.HintSite
---@field pin boolean|nil The version is not written in the file, a fix pins it.
---@field via string|nil `group:artifact` of the declared dependency that pulls a transitive artifact in.

---@param ctx java-tools.server.Ctx
---@return 'pom'|'script'|'catalog'|nil
function M.kind(ctx)
  if vim.fs.basename(ctx.path) == 'pom.xml' then
    return 'pom'
  end

  local kind = require('java-tools.tools.gradle.server').kind(ctx)

  return (kind == 'script' or kind == 'catalog') and kind or nil
end

---A release number worth asking about: not a dynamic version or a range.
---@param v string|nil
---@return boolean
local function checkable(v)
  return v ~= nil and version.safe(v) and v:match('^%d') ~= nil and not v:match('%+$')
end

---The BOMs a build file applies, Spring Boot's first.
---@param ctx java-tools.server.Ctx
---@param p java-tools.Project
---@return java-tools.Coordinate[]
function M.boms(ctx, p)
  local out = {}
  local kind = M.kind(ctx)

  if p.spring_boot then
    table.insert(out, bom.spring_boot(p.spring_boot))
  end

  if kind == 'pom' then
    local info = pom.read(ctx.text)

    for _, d in ipairs(info.deps) do
      local v = d.managed and d.scope == 'import' and pom.resolve(info, d.v)

      if v and checkable(v) then
        table.insert(out, { g = d.g, a = d.a, v = v })
      end
    end
  elseif kind == 'script' then
    for _, d in ipairs(require('java-tools.tools.gradle.build').deps(ctx.lines)) do
      if d.platform and d.g and checkable(d.v) then
        table.insert(out, { g = d.g, a = d.a, v = d.v })
      end
    end
  end

  return out
end

---The range of the text of a pom element.
---@param ctx java-tools.server.Ctx
---@param node java-tools.pom.Node
---@return lsp.Range
local function node_range(ctx, node)
  local row, col = util.offset_to_pos(ctx.text, node.text_s)
  local erow, ecol = util.offset_to_pos(ctx.text, node.text_e + 1)

  return {
    start = util.to_lsp(ctx.lines[row + 1], row, col),
    ['end'] = util.to_lsp(ctx.lines[erow + 1], erow, ecol),
  }
end

---The element that holds a version: the property when it is `${property}`, else the element.
---@param info java-tools.pom.Info
---@param vnode java-tools.pom.Node
---@return java-tools.pom.Node
local function holder(info, vnode)
  local prop = (vnode.text or ''):match('^%${([^}]+)}$')

  return prop and info.properties[prop] and info.properties[prop].node.text_s and info.properties[prop].node or vnode
end

---Sites of a pom.xml.
---@param ctx java-tools.server.Ctx
---@param managed table<string, string> versions the BOMs manage
---@return java-tools.AuditSite[]
local function pom_sites(ctx, managed)
  local info = pom.read(ctx.text)
  local uri = vim.uri_from_fname(ctx.path)
  local out = {}

  ---Where the version of a dependency of the same pom's management is written.
  local function management_of(d, pool)
    for _, m in ipairs(pool) do
      local vnode = m.managed and m.g == d.g and m.a == d.a and pom.child(m.node, 'version')

      if vnode and vnode.text_s then
        return vnode
      end
    end
  end

  for _, pool in ipairs { info.deps, info.plugins } do
    for _, d in ipairs(pool) do
      local own = pom.child(d.node, 'version')
      local vnode = own and own.text_s and own or management_of(d, pool)
      local current = vnode and pom.resolve(info, vnode.text)
      local name = pom.child(d.node, 'artifactId')

      if not vnode and not d.plugin then
        current = managed[d.g .. ':' .. d.a]
      end

      if checkable(current) and name and name.text_s and d.g ~= '' and d.scope ~= 'import' then
        local site = { g = d.g, a = d.a, current = current }
        local written_here = own ~= nil and vnode == own

        site.range = node_range(ctx, written_here and own or name)

        if vnode and (not written_here or holder(info, vnode) ~= vnode) then
          site.target = { uri = uri, range = node_range(ctx, holder(info, vnode)) }
        end

        site.pin = vnode == nil
        table.insert(out, site)
      end
    end
  end

  return out
end

---The range of the coordinate `group:artifact` in a script line.
---@param d java-tools.gradle.Dep
---@return lsp.Range|nil
local function coordinate_range(d)
  local s, e = d.line:find(d.g .. ':' .. d.a, 1, true)

  if s then
    return { start = util.to_lsp(d.line, d.row, s - 1), ['end'] = util.to_lsp(d.line, d.row, e) }
  end
end

---Sites of a Gradle build script or version catalog.
---@param ctx java-tools.server.Ctx
---@param kind 'script'|'catalog'
---@param managed table<string, string> versions the BOMs manage
---@return java-tools.AuditSite[]
local function gradle_sites(ctx, kind, managed)
  local out = {}

  for _, site in ipairs(require('java-tools.tools.gradle.hints').sites(ctx)) do
    -- Plugins of the portal are not artifacts of Maven Central, OSV does not list them.
    if not site.repo and checkable(site.current) then
      table.insert(out, site)
    end
  end

  if kind == 'script' then
    for _, d in ipairs(require('java-tools.tools.gradle.build').deps(ctx.lines)) do
      local v = d.g and not d.v and not d.alias and managed[d.g .. ':' .. d.a]
      local range = v and coordinate_range(d)

      if range and checkable(v) then
        table.insert(out, { g = d.g, a = d.a, current = v, range = range, pin = true })
      end
    end
  end

  return out
end

---The whole line, from its first character, as a range.
---@param ctx java-tools.server.Ctx
---@param row integer
---@return lsp.Range
local function line_range(ctx, row)
  local line = ctx.lines[row + 1] or ''

  return { start = { line = row, character = #line:match('^%s*') }, ['end'] = { line = row, character = #line } }
end

---Artifacts the resolved tree pulls in through a dependency of this file.
---@param ctx java-tools.server.Ctx
---@param p java-tools.Project
---@return java-tools.AuditSite[]
local function transitive_sites(ctx, p)
  local resolved = analysis.resolved(p)
  local out = {}

  if not resolved then
    return out
  end

  local rows = conflicts.declared_rows(ctx.path, ctx.lines)
  local here = conflicts.module_of(p, ctx.path, ctx.lines)
  local seen = {}

  for _, r in ipairs(resolved) do
    local id = r.g .. ':' .. r.a
    local key = r.direct .. '|' .. id .. ':' .. r.v

    if (r.module == nil or r.module == here) and r.direct ~= id and rows[r.direct] and not seen[key] then
      seen[key] = true
      table.insert(out, { g = r.g, a = r.a, current = r.v, range = line_range(ctx, rows[r.direct]), via = r.direct })
    end
  end

  return out
end

---Every artifact of a build file to check, declared and transitive.
---@param ctx java-tools.server.Ctx
---@param p java-tools.Project
---@param managed table<string, string> versions the BOMs manage
---@return java-tools.AuditSite[]
function M.of(ctx, p, managed)
  local kind = M.kind(ctx)
  local out = {}

  if kind == 'pom' then
    out = pom_sites(ctx, managed)
  elseif kind then
    out = gradle_sites(ctx, kind, managed)
  end

  if kind == 'pom' or kind == 'script' then
    vim.list_extend(out, transitive_sites(ctx, p))
  end

  return out
end

return M
