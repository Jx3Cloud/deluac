---@mod java-tools.tools.maven.conflicts.analysis conflict analysis
---
---@brief [[
---Finds the artifacts a Maven or Gradle build resolves to a different version than
---some dependency asked for. Runs the dependency tree in the background once per
---change of the build files and caches the result per project.
---@brief ]]

local resolved_of = require('java-tools.tools.maven.conflicts.resolved')

local M = {}

---@class java-tools.Conflict
---@field id string `group:artifact` of the artifact with several versions
---@field selected string version the build uses
---@field requests { v: string, by: string, direct: string|nil }[] who asks for which version; `direct` is the declared
---dependency it comes through
---@field kind 'conflict'|'managed'|'failed'
---@field module string|nil Maven artifactId or Gradle project path ('' for the root) it happens in

---Per root: { stamp, running, conflicts, resolved }.
local results = {} ---@type table<string, java-tools.ConflictRun>

---@class java-tools.ConflictRun
---@field stamp string
---@field running boolean
---@field conflicts java-tools.Conflict[]|nil
---@field resolved java-tools.Resolved[]|nil Every artifact the build resolves.
---@field err string|nil

---Callbacks of requests that came in while a run was going, per root.
local waiting = {} ---@type table<string, fun()[]>

---@param roots java-tools.DepNode[]
---@return java-tools.Conflict[]
function M.from_maven(roots)
  local by_id = {} ---@type table<string, java-tools.Conflict>

  -- A reactor prints one tree per module, and each module resolves on its own.
  require('java-tools.tools.maven.tree').walk(roots, function(node, parents)
    local id = node.g .. ':' .. node.a
    local module = parents[1].a
    local key = module .. '|' .. id
    local direct = parents[2] and (parents[2].g .. ':' .. parents[2].a) or id
    local by = parents[#parents] and (parents[#parents].g .. ':' .. parents[#parents].a) or 'project'

    local function entry(kind)
      by_id[key] = by_id[key] or { id = id, module = module, selected = node.v, requests = {}, kind = kind }
      return by_id[key]
    end

    if node.omitted and node.omitted:find('conflict with') then
      local winner = node.omitted:match('conflict with ([^%s;%)]+)')
      local e = entry('conflict')
      e.selected = winner or e.selected
      table.insert(e.requests, { v = node.v, by = by, direct = direct })
    elseif node.managed_from then
      local e = entry(by_id[key] and by_id[key].kind or 'managed')
      e.selected = node.v
      table.insert(e.requests, { v = node.managed_from, by = by, direct = direct })
    elseif by_id[key] and not node.omitted then
      by_id[key].selected = node.v
    end
  end)

  local out = vim.tbl_values(by_id)

  table.sort(out, function(x, y)
    return x.id .. x.module < y.id .. y.module
  end)

  return out
end

---@param roots java-tools.GradleDepNode[]
---@param module? string the project path the tree belongs to
---@return java-tools.Conflict[]
function M.from_gradle(roots, module)
  local by_id = {}

  local function go(nodes, by, direct)
    for _, n in ipairs(nodes) do
      local id = n.g .. ':' .. n.a
      local d = direct or id

      if not n.project and n.requested and n.v and n.requested ~= n.v then
        by_id[id] = by_id[id] or { id = id, module = module, selected = n.v, requests = {}, kind = 'conflict' }
        table.insert(by_id[id].requests, { v = n.requested, by = by, direct = d })
      end

      if n.failed then
        by_id[id] = by_id[id] or { id = id, module = module, selected = n.v or '?', requests = {}, kind = 'failed' }
        by_id[id].kind = 'failed'
        table.insert(by_id[id].requests, { v = n.requested or '?', by = by, direct = d })
      end

      go(n.children, n.project and ('project ' .. n.project) or id, d)
    end
  end

  go(roots, 'build script', nil)

  local out = vim.tbl_values(by_id)

  table.sort(out, function(x, y)
    return x.id < y.id
  end)

  return out
end

---Cached conflicts of a project, or nil. Starts the analysis in the background
---when the build files changed since the last one.
---@param p java-tools.Project
---@param on_done? fun()
---@return java-tools.Conflict[]|nil
function M.get(p, on_done)
  local r = results[p.root]

  if r and r.stamp == p.stamp then
    return r.conflicts
  end

  if r and r.running then
    if on_done then
      table.insert(waiting[p.root], on_done)
    end

    return r.conflicts
  end

  results[p.root] = { stamp = p.stamp, running = true, conflicts = r and r.conflicts, resolved = r and r.resolved }
  waiting[p.root] = { on_done }

  local function finish(conflicts, err, resolved)
    results[p.root] = { stamp = p.stamp, running = false, conflicts = conflicts, resolved = resolved, err = err }

    for _, fn in ipairs(waiting[p.root]) do
      fn()
    end

    waiting[p.root] = {}
  end

  if p.build == 'maven' then
    require('java-tools.tools.maven.actions').dependency_tree(p, true, function(roots, err)
      finish(roots and M.from_maven(roots) or nil, err, roots and resolved_of.from_maven(roots) or nil)
    end)
  elseif p.build == 'gradle' then
    require('java-tools.tools.gradle.actions').project_trees(p, 'runtimeClasspath', function(trees, err)
      local list, resolved = nil, nil

      if trees then
        list, resolved = {}, {}
        local paths = vim.tbl_keys(trees)
        table.sort(paths)

        for _, path in ipairs(paths) do
          vim.list_extend(list, M.from_gradle(trees[path], path))
          vim.list_extend(resolved, resolved_of.from_gradle(trees[path], path))
        end
      end

      if not (list and p.spring_boot) then
        return finish(list, err, resolved)
      end

      -- With Spring Boot's BOM, a bump of a managed artifact is the BOM at work.
      local central = require('java-tools.tools.maven.central')

      central.boot_managed(p.spring_boot, function(managed)
        for _, c in ipairs(list) do
          local g, a = c.id:match('^([^:]+):(.+)$')

          if c.kind == 'conflict' and central.is_managed(managed, g, a) then
            c.kind = 'managed'
          end
        end

        finish(list, err, resolved)
      end)
    end)
  else
    finish {}
  end

  return r and r.conflicts
end

---Every artifact the last analysis resolved, or nil before it finished once.
---@param p java-tools.Project
---@return java-tools.Resolved[]|nil
function M.resolved(p)
  local r = results[p.root]

  return r and r.resolved
end

---Calls back once the analysis of the current build files has finished, running it when
---the files changed since the last one.
---@param p java-tools.Project
---@param cb fun(resolved: java-tools.Resolved[]|nil, err: string|nil)
function M.ready(p, cb)
  local function deliver()
    local r = results[p.root]

    cb(r and r.resolved, r and r.err)
  end

  local r = results[p.root]

  if r and r.stamp == p.stamp and not r.running then
    return deliver()
  end

  M.get(p, deliver)
end

---Runs the analysis now and calls back.
---@param p java-tools.Project
---@param cb fun(conflicts: java-tools.Conflict[]|nil, err: string|nil)
function M.refresh(p, cb)
  results[p.root] = nil
  M.get(p, function()
    local r = results[p.root]
    cb(r and r.conflicts, r and r.err)
  end)
end

---@param p java-tools.Project
---@param id string
---@param module? string
---@return java-tools.Conflict|nil
function M.find(p, id, module)
  for _, c in ipairs((results[p.root] or {}).conflicts or {}) do
    if c.id == id and (module == nil or c.module == module) then
      return c
    end
  end
end

return M
