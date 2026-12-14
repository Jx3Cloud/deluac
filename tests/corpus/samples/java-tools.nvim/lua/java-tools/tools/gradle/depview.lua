---@mod java-tools.tools.gradle.depview interactive dependency tree
---
---@brief [[
---The resolved dependencies of a configuration in the side panel the Maven and Gradle
---tools share (|java-tools.tools.maven.treeview|). Gradle's tree is adapted to its
---nodes, so folds, `zR` and `zM` work as in the other panels.
---
---Keys besides the tree ones:
---  gd  open the build file line that declares the dependency, or the one that
---      brought it in when it is transitive
---  /   search by name, `n` and `N` for the next and previous match
---  c   pick another configuration
---
---A dependency that resolved to another version than the one requested is marked
---with a warning sign and the requested version, a failed one in red.
---@brief ]]

local async = require('java-tools.core.async')
local build = require('java-tools.tools.gradle.build')
local edit = require('java-tools.tools.maven.edit')
local scripts = require('java-tools.tools.gradle.script')
local toml = require('java-tools.tools.gradle.toml')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local actions = require('java-tools.tools.gradle.actions')
local treeview = require('java-tools.tools.maven.treeview')

local M = {}

M.CONFIGURATIONS = {
  'runtimeClasspath',
  'compileClasspath',
  'testRuntimeClasspath',
  'testCompileClasspath',
  'annotationProcessor',
}

---@class java-tools.gradle.DepData
---@field coords string[] `group:artifact` of the node, then of its ancestors up to the top
---@field conflict boolean resolved to another version than requested

---Tree nodes for parsed Gradle nodes.
---@param nodes java-tools.GradleDepNode[]
---@param ancestors? string[] coordinates above the nodes, nearest first
---@return java-tools.TreeNode[]
function M.convert(nodes, ancestors)
  return vim.tbl_map(function(n)
    local coords = vim.list_extend({ n.g .. ':' .. n.a }, ancestors or {})
    local conflict = n.requested ~= nil and n.v ~= nil and n.requested ~= n.v
    local detail = n.v or ''

    if conflict then
      detail = ('⚠ %s → %s'):format(n.requested, n.v)
    end

    if n.failed then
      detail = detail .. ' FAILED'
    elseif n.repeated then
      detail = detail .. ' (*)'
    elseif n.constraint then
      detail = detail .. ' (c)'
    end

    local kids = M.convert(n.children, coords)

    return {
      label = n.project and ('project ' .. n.project) or (n.g .. ':' .. n.a),
      icon = n.project and '' or '',
      detail = detail,
      hl = (n.failed and 'DiagnosticError') or (conflict and 'DiagnosticWarn') or (n.repeated and 'Comment') or nil,
      children = #kids > 0 and kids or nil,
      data = { coords = coords, conflict = conflict },
    }
  end, nodes)
end

---The build file line that declares `g:a`: a dependency of a script or an entry of the catalog.
---@param p java-tools.Project
---@param coord string `group:artifact`
---@return { file: string, row: integer }|nil
function M.declaration(p, coord)
  for _, f in ipairs(p.build_files) do
    local base = vim.fs.basename(f)

    if base:match('^build%.gradle') then
      for _, d in ipairs(build.deps(edit.lines(f))) do
        if d.g and d.g .. ':' .. d.a == coord then
          return { file = f, row = d.row }
        end
      end
    end
  end

  for _, ref in ipairs(toml.files(p.root)) do
    for _, l in ipairs(toml.catalog(edit.lines(ref.path)).libraries) do
      if l.g .. ':' .. l.a == coord then
        return { file = ref.path, row = l.row }
      end
    end
  end
end

---The path from the roots to the first node after `from` whose label matches.
---@param roots java-tools.TreeNode[]
---@param query string
---@param from? java-tools.TreeNode node to search after, forward or backward
---@param backward? boolean
---@return java-tools.TreeNode[]|nil path, java-tools.TreeNode|nil
local function find(roots, query, from, backward)
  local flat = {}

  local function walk(nodes, path)
    for _, n in ipairs(nodes) do
      local here = vim.list_extend(vim.list_slice(path, 1, #path), { n })
      table.insert(flat, here)

      if type(n.children) == 'table' then
        walk(n.children, here)
      end
    end
  end

  walk(roots, {})

  local start = 0

  for i, path in ipairs(flat) do
    if path[#path] == from then
      start = i
    end
  end

  for step = 1, #flat do
    local i = backward and ((start - step - 1) % #flat + 1) or ((start + step - 1) % #flat + 1)
    local node = flat[i][#flat[i]]

    if node.label:lower():find(query:lower(), 1, true) then
      return flat[i], node
    end
  end
end

---Opens the panel on a configuration.
---@param p java-tools.Project
---@param conf string
function M.open(p, conf)
  local query ---@type string|nil
  local view ---@type java-tools.TreeView

  local function load(v)
    local function show(roots)
      v.roots = roots
      treeview.render(v)
    end

    local multi = #scripts.settings(p.root).projects > 0

    if multi then
      actions.project_trees(p, conf, function(trees, err)
        if not trees then
          return util.error('gradle dependencies failed:\n' .. (err or ''))
        end

        local paths = vim.tbl_keys(trees)
        table.sort(paths)

        show(vim.tbl_map(function(path)
          return {
            label = path == '' and 'root project' or path,
            icon = '',
            expanded = true,
            children = M.convert(trees[path]),
          }
        end, paths))
      end)
    else
      actions.dependency_tree(p, conf, function(roots, err)
        if not roots then
          return util.error('gradle dependencies failed:\n' .. (err or ''))
        end

        show(M.convert(roots))
      end)
    end
  end

  local function conflicts()
    local n = 0

    local function walk(nodes)
      for _, node in ipairs(nodes) do
        n = n + ((node.data and node.data.conflict) and 1 or 0)
        walk(type(node.children) == 'table' and node.children or {})
      end
    end

    walk(view and view.roots or {})

    return n
  end

  local function search(v, backward)
    local node = treeview.current(v)
    local path, target = find(v.roots, query, node, backward)

    if not path then
      return util.warn('No dependency matches ' .. query)
    end

    for _, n in ipairs(path) do
      n.expanded = n ~= target or n.expanded
    end

    treeview.render(v)

    for row, r in pairs(v.rows) do
      if r.node == target then
        vim.api.nvim_win_set_cursor(v.win, { row, 0 })
      end
    end
  end

  view = treeview.open('gradle-deps:' .. p.root .. ':' .. conf, {
    title = 'Dependencies',
    roots = {},
    width = 64,
    header = function()
      return {
        ' ' .. conf .. '  ' .. vim.fs.basename(p.root),
        (' %d version conflict%s · ? keys'):format(conflicts(), conflicts() == 1 and '' or 's'),
        '',
      }
    end,
    refresh = load,
    keys = {
      {
        'gd',
        'Go to the declaring build file line',
        function(node)
          for _, coord in ipairs(node and node.data and node.data.coords or {}) do
            local at = M.declaration(p, coord)

            if at then
              vim.cmd.wincmd('p')
              return util.jump(at.file, at.row, 0)
            end
          end

          util.warn('No build file declares this dependency')
        end,
      },
      {
        '/',
        'Search by name',
        function(_, v)
          async.run(function()
            query = ui.input('Search dependencies', query)

            if query then
              search(v, false)
            end
          end)
        end,
      },
      {
        'n',
        'Next match',
        function(_, v)
          if query then
            search(v, false)
          end
        end,
      },
      {
        'N',
        'Previous match',
        function(_, v)
          if query then
            search(v, true)
          end
        end,
      },
      {
        'c',
        'Pick another configuration',
        function(_, v)
          async.run(function()
            local picked = ui.pick_one(M.CONFIGURATIONS, 'Configuration')

            if picked and picked ~= conf then
              M.open(p, picked)
              pcall(vim.api.nvim_win_close, v.win, true)
            end
          end)
        end,
      },
    },
  })

  load(view)
end

return M
