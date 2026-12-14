---@mod java-tools.tools.gradle.actions.tree Gradle dependency tree
---
---@brief [[
---Runs `gradle dependencies` for one project or the whole build. The tree itself is
---shown by |java-tools.tools.gradle.depview|, here are the runs and the report of
---artifacts requested with different versions.
---@brief ]]

local util = require('java-tools.core.util')

local scripts = require('java-tools.tools.gradle.script')
local settings = require('java-tools.tools.gradle.actions.settings')
local term = require('java-tools.core.term')

local M = {}

---Runs `dependencies` for a configuration in the background.
---@param p java-tools.Project
---@param conf string
---@param cb fun(roots: java-tools.GradleDepNode[]|nil, err: string|nil, lines: string[]|nil)
function M.dependency_tree(p, conf, cb)
  local cmd = settings.base(p, true)
  vim.list_extend(cmd, { 'dependencies', '--configuration', conf })

  term.background(cmd, p.root, function(code, stdout, stderr)
    if code ~= 0 then
      return cb(nil, (stderr ~= '' and stderr or stdout):sub(1, 1500))
    end

    local lines = util.lines(stdout)
    local parsed = require('java-tools.tools.gradle.tree').parse(lines)

    cb(parsed[conf] or {}, nil, lines)
  end, 'Resolving ' .. conf)
end

---Resolves a configuration of every project of the build in one Gradle run.
---@param p java-tools.Project
---@param conf string
---@param cb fun(trees: table<string, java-tools.GradleDepNode[]>|nil, err: string|nil)
function M.project_trees(p, conf, cb)
  local cmd = settings.base(p, true)
  local paths = { '' }
  vim.list_extend(paths, scripts.settings(p.root).projects)

  -- Only projects with sources have a runtime classpath. Asking one without it, like
  -- a root that only aggregates, fails the whole run.
  for _, path in ipairs(paths) do
    if util.is_dir(vim.fs.joinpath(scripts.dir_of(p.root, path), 'src', 'main')) then
      vim.list_extend(cmd, { path .. ':dependencies', '--configuration', conf })
    end
  end

  if #cmd == #settings.base(p, true) then
    return cb {}
  end

  table.insert(cmd, '--continue')

  term.background(cmd, p.root, function(_, stdout, stderr)
    local tree = require('java-tools.tools.gradle.tree')
    local trees = {}

    for path, lines in pairs(tree.split_projects(util.lines(stdout))) do
      trees[path] = tree.parse(lines)[conf] or {}
    end

    if vim.tbl_isempty(trees) then
      return cb(nil, (stderr ~= '' and stderr or stdout):sub(1, 1500))
    end

    cb(trees)
  end, 'Resolving ' .. conf)
end

function M.dependencies(args)
  local p = settings.current()

  if p then
    require('java-tools.tools.gradle.depview').open(p, args[1] or 'runtimeClasspath')
  end
end

function M.analyze(args)
  local p = settings.current()

  if not p then
    return
  end

  local conf = args[1] or 'runtimeClasspath'

  M.dependency_tree(p, conf, function(roots, err)
    if not roots then
      util.error('gradle dependencies failed:\n' .. (err or ''))
      return
    end

    local conflicts = require('java-tools.tools.gradle.tree').conflicts(roots)
    local lines = {
      ('# %s: %d artifact%s with different requested versions'):format(conf, #conflicts, #conflicts == 1 and '' or 's'),
      '',
    }

    for _, c in ipairs(conflicts) do
      table.insert(lines, ('## %s → %s%s'):format(c.id, c.selected or '?', c.failed and '  FAILED' or ''))

      for _, r in ipairs(c.requests) do
        table.insert(lines, ('- %s asks for %s'):format(r.by, r.v))
      end

      table.insert(lines, '')
    end

    util.scratch('java-tools://gradle-conflicts/' .. conf, lines, { filetype = 'markdown' })
  end)
end

return M
