---@mod java-tools.tools.gradle.panel the Gradle panel
---
---@brief [[
---A side panel for the Gradle build:
---
---  Tasks         by group, <CR> runs one (listed once, then cached until a build file changes)
---  Dependencies  what the build scripts declare, then the resolved runtime classpath
---
---Keys besides the tree ones (`?` lists all):
---  r  run tasks         R  run the last again
---  a  add dependency    x  remove the dependency under the cursor
---  u  upgrades          t  dependencies view    c  conflicts
---  O  offline on/off    gr reload in jdtls      gd go to the line
---@brief ]]

local actions = require('java-tools.tools.gradle.actions')
local build = require('java-tools.tools.gradle.build')
local depview = require('java-tools.tools.gradle.depview')
local edit = require('java-tools.tools.maven.edit')
local tasks_of = require('java-tools.tools.gradle.tasks')
local treeview = require('java-tools.tools.maven.treeview')
local util = require('java-tools.core.util')

local M = {}

---@param p java-tools.Project
---@return java-tools.TreeNode[]
local function roots_for(p)
  local tasks = {
    label = 'Tasks',
    icon = '',
    expanded = true,
    children = function(done)
      tasks_of.get(p, function(list, err)
        if err and #list == 0 then
          done { { label = 'Failed: ' .. err:gsub('\n', ' '):sub(1, 120), hl = 'DiagnosticError' } }
          return
        end

        local groups, order = {}, {}

        for _, t in ipairs(list) do
          if not groups[t.group] then
            groups[t.group] = {}
            table.insert(order, t.group)
          end

          table.insert(groups[t.group], {
            label = t.name,
            icon = '',
            detail = t.desc,
            action = function()
              actions.run_tasks(p, t.name)
            end,
          })
        end

        done(vim.tbl_map(function(g)
          return {
            label = g,
            icon = '',
            children = groups[g],
            expanded = g:match('^Application') ~= nil or g:match('^Build$') ~= nil,
          }
        end, order))
      end)
    end,
  }

  local scripts = require('java-tools.tools.gradle.script')
  local declared = {}

  for _, f in ipairs(p.build_files) do
    local base = vim.fs.basename(f)

    if base == 'build.gradle' or base == 'build.gradle.kts' then
      local deps = {}

      for _, d in ipairs(build.deps(edit.lines(f))) do
        local label = d.alias or (d.project and ('project ' .. d.project)) or (d.g .. ':' .. d.a)

        table.insert(deps, {
          label = (d.platform and 'platform ' or '') .. label,
          icon = d.project and '' or '',
          detail = d.conf .. (d.v and (' ' .. d.v) or ''),
          data = { kind = 'dep', dep = d, file = f },
        })
      end

      local path = scripts.project_of(p.root, f)

      table.insert(declared, {
        label = path == '' and 'root project' or path,
        icon = '',
        expanded = true,
        children = deps,
      })
    end
  end

  table.insert(declared, {
    label = 'Resolved runtime classpath',
    icon = '󰙅',
    hl = 'Title',
    children = function(done)
      actions.dependency_tree(p, 'runtimeClasspath', function(nodes, err)
        if not nodes then
          done { { label = 'Failed: ' .. (err or ''):gsub('\n', ' '):sub(1, 120), hl = 'DiagnosticError' } }
          return
        end

        done(depview.convert(nodes))
      end)
    end,
  })

  -- Subprojects and included builds, each with the tasks people run most.
  local settings = scripts.settings(p.root)
  local projects = {}
  local common = { 'build', 'test', 'check', 'clean', 'dependencies' }

  if p.spring_boot then
    vim.list_extend(common, { 'bootRun', 'bootJar', 'bootBuildImage' })
  end

  local function project_node(path, label, icon)
    return {
      label = label,
      icon = icon,
      children = vim.tbl_map(function(task)
        return {
          label = task,
          icon = '',
          action = function()
            actions.run_tasks(p, path .. ':' .. task)
          end,
        }
      end, common),
    }
  end

  for _, path in ipairs(settings.projects) do
    table.insert(projects, project_node(path, path, ''))
  end

  for _, dir in ipairs(settings.builds) do
    table.insert(projects, project_node(':' .. vim.fs.basename(dir), dir .. ' (included build)', ''))
  end

  local out = { tasks }

  if #projects > 0 then
    table.insert(out, { label = 'Projects', icon = '', expanded = true, children = projects })
  end

  table.insert(out, { label = 'Dependencies', icon = '', children = declared })

  return out
end

---@param p java-tools.Project
---@param key string
---@return string
local function flag(p, key)
  return actions.settings(p.root)[key] and 'on' or 'off'
end

function M.open()
  local p = actions.current()

  if not p then
    return
  end

  local function from_source(fn)
    return function()
      vim.cmd.wincmd('p')
      fn()
    end
  end

  ---@param key 'offline'|'skip_tests'|'build_cache'|'config_cache'
  local function toggle(lhs, desc, key)
    return {
      lhs,
      desc,
      function(_, view)
        local s = actions.settings(p.root)
        s[key] = not s[key]
        actions.save_settings()
        treeview.render(view)
      end,
    }
  end

  treeview.open('gradle:' .. p.root, {
    title = 'Gradle',
    roots = roots_for(p),
    header = function()
      return {
        ' Gradle  ' .. vim.fs.basename(p.root),
        (' offline %s · skip tests %s · build cache %s · config cache %s · %s'):format(
          flag(p, 'offline'),
          flag(p, 'skip_tests'),
          flag(p, 'build_cache'),
          flag(p, 'config_cache'),
          p.wrapper and 'wrapper' or 'gradle on PATH'
        ),
        ' ? keys',
        '',
      }
    end,
    refresh = function(view)
      view.roots = roots_for(require('java-tools.core.project').get(p.root))
      treeview.render(view)
    end,
    keys = {
      { 'r', 'Run tasks', from_source(function()
        actions.run {}
      end) },
      { 'R', 'Run the last tasks again', from_source(actions.rerun) },
      { 'a', 'Add a dependency', from_source(function()
        actions.add {}
      end) },
      {
        'x',
        'Remove the dependency under the cursor',
        function(node, view)
          if not (node and node.data and node.data.kind == 'dep') then
            util.warn('Put the cursor on a declared dependency')
            return
          end

          if edit.apply(node.data.file, { build.remove(node.data.dep) }) then
            view.refresh(view)
          end
        end,
      },
      {
        'gd',
        'Go to the line',
        function(node)
          if node and node.data and node.data.dep then
            vim.cmd.wincmd('p')
            vim.cmd.edit(vim.fn.fnameescape(node.data.file))
            vim.api.nvim_win_set_cursor(0, { node.data.dep.row + 1, 0 })
          end
        end,
      },
      { 'u', 'Upgrades', from_source(actions.upgrade) },
      { 't', 'Dependencies view', from_source(function()
        actions.dependencies {}
      end) },
      { 'c', 'Conflicts', from_source(function()
        actions.analyze {}
      end) },
      toggle('O', 'Offline on/off', 'offline'),
      toggle('S', 'Skip tests on/off', 'skip_tests'),
      toggle('B', 'Build cache on/off', 'build_cache'),
      toggle('C', 'Configuration cache on/off', 'config_cache'),
      { 'gr', 'Reload in jdtls', from_source(actions.reload) },
    },
  })
end

return M
