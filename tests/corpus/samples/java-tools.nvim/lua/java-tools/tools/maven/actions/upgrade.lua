---@mod java-tools.tools.maven.actions.upgrade Maven upgrades
---
---@brief [[
---Finds dependencies, plugins and the parent with a newer release on Maven Central
---and bumps the ones the user picks.
---@brief ]]

local edit = require('java-tools.tools.maven.edit')
local pom = require('java-tools.tools.maven.pom')
local settings = require('java-tools.tools.maven.actions.settings')
local upgrades = require('java-tools.tools.maven.upgrades')

local M = {}

---@class java-tools.Upgrade
---@field file string
---@field dep java-tools.pom.Dep
---@field current string
---@field latest string
---@field via string|nil property name

---Finds deps, plugins and the parent with a newer release. Calls back with the list.
---@param p java-tools.Project
---@param cb fun(upgrades: java-tools.Upgrade[])
function M.find_upgrades(p, cb)
  local candidates = {}

  for _, file in ipairs(p.build_files) do
    if vim.fs.basename(file) == 'pom.xml' then
      local info = pom.read(edit.text(file))
      local list = vim.list_extend(vim.list_extend({}, info.deps), info.plugins)

      if info.parent and info.parent.v then
        local parent_dep = {
          g = info.parent.g,
          a = info.parent.a,
          v = info.parent.v,
          node = info.parent.node,
          managed = false,
          plugin = false,
          parent = true,
        }
        table.insert(list, 1, parent_dep)
      end

      for _, d in ipairs(list) do
        local current = pom.resolve(info, d.v)

        if current and not current:find('${', 1, true) and d.g ~= '' and d.a ~= '' then
          local prop = (d.v or ''):match('^%${([^}]+)}$')
          table.insert(candidates, { file = file, dep = d, current = current, via = prop })
        end
      end
    end
  end

  upgrades.newer(candidates, function(c)
    return c.dep.g, c.dep.a
  end, cb)
end

---Edit that moves the parent version.
---@param text string
---@param node java-tools.pom.Node
---@param version string
local function parent_edit(text, node, version)
  local vnode = pom.child(node, 'version')
  return vnode and pom.set_text(text, vnode, version)
end

---Applies chosen upgrades, grouped by file.
---@param picked java-tools.Upgrade[]
function M.apply_upgrades(picked)
  for file, list in pairs(upgrades.by_file(picked)) do
    local text = edit.text(file)
    local edits = {}
    local done_props = {}

    for _, u in ipairs(list) do
      -- A property shared by several artifacts changes once.
      if not (u.via and done_props[u.via]) then
        local info = pom.read(text)
        local e

        if u.dep.parent then
          e = parent_edit(text, info.parent.node, u.latest)
        else
          local fresh

          for _, d in ipairs(vim.list_extend(vim.list_extend({}, info.deps), info.plugins)) do
            if d.g == u.dep.g and d.a == u.dep.a and d.managed == u.dep.managed and d.plugin == u.dep.plugin then
              fresh = d
            end
          end

          e = fresh and pom.set_version(text, fresh, u.latest)
        end

        if e then
          -- Each edit changes one line, so apply as we go and keep reading fresh text.
          text = table.concat(pom.apply(vim.split(text, '\n', { plain = true }), e), '\n')
          table.insert(edits, e)

          if u.via then
            done_props[u.via] = true
          end
        end
      end
    end

    -- Single-line replacements: rows don't move, so they apply in any order.
    edit.apply(file, edits)
  end
end

function M.upgrade()
  local p = settings.current()

  if not p then
    return
  end

  upgrades.review(function(cb)
    M.find_upgrades(p, cb)
  end, function(u)
    local kind = u.dep.parent and 'parent ' or (u.dep.plugin and 'plugin ' or '')

    return ('%s%s:%s  %s → %s%s'):format(
      kind,
      u.dep.g,
      u.dep.a,
      u.current,
      u.latest,
      u.via and ('  (${' .. u.via .. '})') or ''
    )
  end, M.apply_upgrades, 'jdtls is reimporting.')
end

return M
