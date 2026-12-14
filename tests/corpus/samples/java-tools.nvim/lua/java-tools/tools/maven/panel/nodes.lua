---@mod java-tools.tools.maven.panel.nodes tree nodes of the Maven panel
---
---@brief [[
---Builds the tree the panel shows: one node per module with its lifecycle phases, plugins
---and their goals, profiles and dependencies.
---@brief ]]

local actions = require('java-tools.tools.maven.actions')
local edit = require('java-tools.tools.maven.edit')
local catalog = require('java-tools.tools.maven.panel.goals')
local pom = require('java-tools.tools.maven.pom')
local term = require('java-tools.core.term')
local util = require('java-tools.core.util')

local M = {}

---@param p java-tools.Project
---@param module string relative path, '' for the root
---@param plugin java-tools.pom.Dep
---@return java-tools.TreeNode
local function plugin_node(p, module, plugin)
  local prefix = catalog.prefix(plugin.a)

  local function goal_nodes(goals)
    return vim.tbl_map(function(goal)
      return {
        label = prefix .. ':' .. goal,
        icon = '',
        action = function()
          actions.run_goals(p, prefix .. ':' .. goal, { module = module })
        end,
      }
    end, goals)
  end

  local known = catalog.KNOWN_GOALS[plugin.a]

  return {
    label = plugin.a,
    icon = '',
    detail = plugin.v,
    data = { kind = 'plugin', dep = plugin },
    children = known and goal_nodes(known) or function(done)
      local cmd = actions.base(p, true)
      vim.list_extend(cmd, { 'help:describe', '-Dplugin=' .. plugin.g .. ':' .. plugin.a })

      term.background(cmd, p.root, function(_, stdout)
        local goals = {}

        for line in stdout:gmatch('[^\n]+') do
          local g = line:match('^' .. util.pesc(prefix) .. ':([%w%-]+)%s*$')

          if g then
            table.insert(goals, g)
          end
        end

        done(#goals > 0 and goal_nodes(goals) or { { label = 'No goals found', hl = 'Comment' } })
      end)
    end,
  }
end

---@param p java-tools.Project
---@param file string
---@return java-tools.TreeNode
local function module_node(p, file)
  local info = pom.read(edit.text(file))
  local dir = vim.fs.dirname(file)
  local module = dir == p.root and '' or dir:sub(#p.root + 2)
  local s = actions.settings(p.root)

  local lifecycle = vim.tbl_map(function(phase)
    return {
      label = phase,
      icon = '',
      action = function()
        actions.run_goals(p, phase, { module = module })
      end,
    }
  end, actions.LIFECYCLE)

  local plugins = {}

  for _, pl in ipairs(info.plugins) do
    if not pl.managed then
      table.insert(plugins, plugin_node(p, module, pl))
    end
  end

  for _, extra in ipairs { 'maven-dependency-plugin', 'versions-maven-plugin' } do
    local present = vim.iter(info.plugins):any(function(x)
      return x.a == extra
    end)

    if not present then
      local g = extra == 'versions-maven-plugin' and 'org.codehaus.mojo' or 'org.apache.maven.plugins'
      table.insert(
        plugins,
        plugin_node(p, module, { g = g, a = extra, node = info.root, managed = false, plugin = true })
      )
    end
  end

  local profiles = vim.tbl_map(function(prof)
    local on = vim.list_contains(s.profiles, prof.id)
    return {
      label = (on and '* ' or '  ') .. prof.id,
      hl = on and 'DiagnosticOk' or nil,
      detail = prof.active_by_default and 'active by default' or nil,
      data = { kind = 'profile', id = prof.id },
    }
  end, info.profiles)

  local deps = {}

  for _, d in ipairs(info.deps) do
    if not d.managed then
      table.insert(deps, {
        label = d.g .. ':' .. d.a,
        icon = '',
        detail = table.concat(
          vim.tbl_filter(function(x)
            return x ~= nil
          end, { pom.resolve(info, d.v), d.scope }),
          ' '
        ),
        data = { kind = 'dep', dep = d, file = file },
      })
    end
  end

  table.insert(deps, {
    label = 'Resolved tree',
    icon = '󰙅',
    hl = 'Title',
    children = function(done)
      actions.dependency_tree(p, false, function(roots, err)
        if not roots then
          done { { label = 'Failed: ' .. (err or ''):gsub('\n', ' '), hl = 'DiagnosticError' } }
          return
        end

        local function convert(node)
          local kids = vim.tbl_map(convert, node.children)
          return {
            label = node.g .. ':' .. node.a,
            detail = node.v .. (node.scope and node.scope ~= 'compile' and (' ' .. node.scope) or ''),
            children = #kids > 0 and kids or nil,
          }
        end

        -- Only this module's tree.
        local mine = roots[1]

        for _, r in ipairs(roots) do
          if r.a == info.a then
            mine = r
          end
        end

        done(mine and vim.tbl_map(convert, mine.children) or {})
      end)
    end,
  })

  local groups = {
    { label = 'Lifecycle', icon = '', children = lifecycle },
    { label = 'Plugins', icon = '', children = plugins },
  }

  if #profiles > 0 then
    table.insert(groups, { label = 'Profiles', icon = '', children = profiles, expanded = true })
  end

  table.insert(groups, { label = 'Dependencies', icon = '', children = deps })

  return {
    label = info.a or vim.fs.basename(dir),
    icon = '',
    hl = 'Title',
    detail = info.packaging ~= 'jar' and info.packaging or nil,
    children = groups,
    expanded = module == '',
    data = { kind = 'module', file = file, module = module },
  }
end

---@param p java-tools.Project
---@return java-tools.TreeNode[]
function M.build_roots(p)
  local roots = {}

  for _, f in ipairs(p.build_files) do
    if vim.fs.basename(f) == 'pom.xml' then
      table.insert(roots, module_node(p, f))
    end
  end

  return roots
end

return M
