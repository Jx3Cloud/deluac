---@mod java-tools.tools.maven.actions.tree Maven dependency tree
---
---@brief [[
---Runs `dependency:tree` and shows the tree or the artifacts with several versions.
---@brief ]]

local util = require('java-tools.core.util')

local settings = require('java-tools.tools.maven.actions.settings')
local term = require('java-tools.core.term')

local M = {}

---Runs dependency:tree in the background and calls back with the roots.
---@param p java-tools.Project
---@param verbose boolean
---@param cb fun(roots: java-tools.DepNode[]|nil, err: string|nil)
function M.dependency_tree(p, verbose, cb)
  local cmd = settings.base(p, true)
  vim.list_extend(cmd, { 'dependency:tree' })

  if verbose then
    table.insert(cmd, '-Dverbose')
  end

  term.background(cmd, p.root, function(code, stdout)
    if code ~= 0 then
      local errs = vim.tbl_filter(function(l)
        return l:match('^%[ERROR%]')
      end, util.lines(stdout))
      cb(nil, table.concat(vim.list_slice(errs, 1, 8), '\n'))
      return
    end

    cb(require('java-tools.tools.maven.tree').parse(util.lines(stdout)))
  end, 'Resolving dependencies')
end

---Renders trees as indented lines.
---@param roots java-tools.DepNode[]
---@return string[]
function M.render_tree(roots)
  local lines = {}

  local function go(node, prefix, last)
    local label = ('%s:%s:%s'):format(node.g, node.a, node.v)

    if node.scope and node.scope ~= 'compile' then
      label = label .. ' (' .. node.scope .. ')'
    end

    if node.omitted then
      label = label .. '  ✗ ' .. node.omitted
    end

    table.insert(lines, prefix .. (last and '└─ ' or '├─ ') .. label)

    for i, c in ipairs(node.children) do
      go(c, prefix .. (last and '   ' or '│  '), i == #node.children)
    end
  end

  for _, r in ipairs(roots) do
    table.insert(lines, ('%s:%s:%s'):format(r.g, r.a, r.v))

    for i, c in ipairs(r.children) do
      go(c, '', i == #r.children)
    end

    table.insert(lines, '')
  end

  return lines
end

function M.tree()
  local p = settings.current()

  if not p then
    return
  end

  M.dependency_tree(p, false, function(roots, err)
    if not roots then
      util.error('dependency:tree failed:\n' .. (err or ''))
      return
    end

    local buf = util.scratch('java-tools://dependencies/' .. vim.fs.basename(p.root), M.render_tree(roots), {
      split = 'botright vnew',
    })
    vim.bo[buf].filetype = 'java-tools-deps'
    vim.wo.wrap = false
  end)
end

function M.analyze()
  local p = settings.current()

  if not p then
    return
  end

  M.dependency_tree(p, true, function(roots, err)
    if not roots then
      util.error('dependency:tree failed:\n' .. (err or ''))
      return
    end

    local conflicts = require('java-tools.tools.maven.tree').conflicts(roots)
    local lines =
      { ('# %d artifact%s with more than one version'):format(#conflicts, #conflicts == 1 and '' or 's'), '' }

    for _, c in ipairs(conflicts) do
      table.insert(lines, ('## %s  %s  → uses %s'):format(c.id, table.concat(c.versions, ', '), c.winner or '?'))

      for _, path in ipairs(c.paths) do
        table.insert(lines, '- ' .. path)
      end

      table.insert(lines, '')
    end

    util.scratch('java-tools://dependency-conflicts/' .. vim.fs.basename(p.root), lines, { filetype = 'markdown' })
  end)
end

return M
