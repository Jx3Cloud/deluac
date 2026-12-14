---@mod java-tools.tools.maven.actions.run Maven goals
---
---@brief [[
---Running goals in the build terminal, the goal picker and the effective POM.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local settings = require('java-tools.tools.maven.actions.settings')
local store = require('java-tools.tools.maven.actions.store')
local term = require('java-tools.core.term')

local M = {}

M.LIFECYCLE = { 'clean', 'validate', 'compile', 'test', 'package', 'verify', 'install', 'site', 'deploy' }

M.COMMON = {
  'clean install',
  'clean package',
  'clean verify',
  'spring-boot:run',
  'spring-boot:build-image',
  'test',
  'dependency:tree',
  'dependency:resolve -Dclassifier=sources',
  'versions:display-dependency-updates',
  'help:effective-pom',
}

---Runs goals in the build terminal and records them in the history.
---@param p java-tools.Project
---@param goals string
---@param opts? { module?: string, focus?: boolean }
function M.run_goals(p, goals, opts)
  opts = opts or {}
  local s = settings.settings(p.root)
  local cmd = settings.base(p)

  if s.skip_tests and not goals:find('test') then
    table.insert(cmd, '-DskipTests')
  end

  if opts.module and opts.module ~= '' and opts.module ~= '.' then
    vim.list_extend(cmd, { '-pl', opts.module, '-am' })
  end

  vim.list_extend(cmd, vim.split(goals, '%s+', { trimempty = true }))
  store.remember(s, goals)

  term.run(cmd, { cwd = p.root, title = 'mvn ' .. goals, focus = opts.focus })
end

function M.run(args)
  local p = settings.current()

  if not p then
    return
  end

  -- Goals run in the module of the current buffer, like the Maven tool window does.
  local module = require('java-tools.tools.maven.modules').of(p, vim.api.nvim_buf_get_name(0))

  if #args > 0 then
    M.run_goals(p, table.concat(args, ' '), { module = module.rel })
    return
  end

  async.run(function()
    local s = settings.settings(p.root)
    local items = {}
    local seen = {}

    for _, list in ipairs { s.history, M.COMMON, M.LIFECYCLE } do
      for _, g in ipairs(list) do
        if not seen[g] then
          seen[g] = true
          table.insert(items, g)
        end
      end
    end

    table.insert(items, 'Type goals…')

    local where = module.rel ~= '' and (module.a or module.rel) or nil
    local goal = ui.pick_one(items, where and ('mvn in ' .. where) or 'mvn', function(g)
      return vim.list_contains(s.history, g) and (g .. '  (recent)') or g
    end)

    if goal == 'Type goals…' then
      goal = ui.input('mvn', s.history[1])
    end

    if not goal then
      return
    end

    if where then
      local scope = ui.pick_one({ 'This module (' .. where .. ')', 'Whole build' }, 'Run ' .. goal .. ' in')

      if not scope then
        return
      end

      M.run_goals(p, goal, { module = scope == 'Whole build' and '' or module.rel })
    else
      M.run_goals(p, goal)
    end
  end)
end

function M.rerun()
  local p = settings.current()

  if not p then
    return
  end

  local last = settings.settings(p.root).history[1]

  if not last then
    util.warn('Nothing run yet in this project')
    return
  end

  M.run_goals(p, last)
end

function M.effective_pom()
  local p = settings.current()

  if not p then
    return
  end

  local out = vim.fn.tempname() .. '.xml'
  local cmd = settings.base(p, true)
  vim.list_extend(cmd, { '-q', 'help:effective-pom', '-Doutput=' .. out })

  term.background(cmd, p.root, function(code, stdout, stderr)
    if code ~= 0 or not util.exists(out) then
      util.error('effective-pom failed:\n' .. (stderr ~= '' and stderr or stdout):sub(1, 1500))
      return
    end

    local lines = util.lines(util.read_file(out) or '')
    os.remove(out)
    util.scratch(
      'java-tools://effective-pom/' .. vim.fs.basename(p.root),
      lines,
      { filetype = 'xml', split = 'tabnew' }
    )
  end, 'Effective POM')
end

return M
