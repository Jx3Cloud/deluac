---@mod java-tools.tools.gradle.actions.run Gradle tasks
---
---@brief [[
---Running tasks in the build terminal and the task picker. The task list comes from
---|java-tools.tools.gradle.tasks|.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local scripts = require('java-tools.tools.gradle.script')
local tasks_of = require('java-tools.tools.gradle.tasks')
local settings = require('java-tools.tools.gradle.actions.settings')
local store = require('java-tools.tools.gradle.actions.store')
local term = require('java-tools.core.term')

local M = {}

---@param p java-tools.Project
---@param tasks string
function M.run_tasks(p, tasks)
  local s = settings.settings(p.root)
  local cmd = settings.base(p)
  local names = vim.split(tasks, '%s+', { trimempty = true })
  vim.list_extend(cmd, names)
  vim.list_extend(cmd, settings.skip_tests_args(s, names))
  store.remember(s, tasks)

  term.run(cmd, { cwd = p.root, title = 'gradle ' .. tasks })
end

---Task names prefixed with a project path, unless they already have one.
---@param tasks string
---@param path string like `:app`, '' for the whole build
---@return string
function M.in_project(tasks, path)
  if path == '' then
    return tasks
  end

  local out = {}

  for t in tasks:gmatch('%S+') do
    table.insert(out, (t:sub(1, 1) == ':' or t:sub(1, 1) == '-') and t or (path .. ':' .. t))
  end

  return table.concat(out, ' ')
end

function M.run(args)
  local p = settings.current()

  if not p then
    return
  end

  -- Tasks run in the subproject of the current buffer, like the Gradle tool window does.
  local here = scripts.project_of(p.root, vim.api.nvim_buf_get_name(0))

  if #args > 0 then
    return M.run_tasks(p, M.in_project(table.concat(args, ' '), here))
  end

  async.run(function()
    local s = settings.settings(p.root)
    local tasks, err = async.await(tasks_of.get, p)

    if err then
      util.warn('Could not list tasks, showing common ones: ' .. err:sub(1, 200))
    end

    local items, seen = {}, {}

    for _, h in ipairs(s.history) do
      seen[h] = true
      table.insert(items, { name = h, desc = 'recent' })
    end

    for _, t in ipairs(tasks) do
      if not seen[t.name] then
        seen[t.name] = true
        table.insert(items, { name = t.name, desc = t.group .. (t.desc ~= '' and (' · ' .. t.desc) or '') })
      end
    end

    for _, c in ipairs(tasks_of.COMMON) do
      if not seen[c] then
        table.insert(items, { name = c, desc = '' })
      end
    end

    table.insert(items, { name = 'Type tasks…', desc = '' })

    local width = 0

    for _, it in ipairs(items) do
      width = math.max(width, #it.name)
    end

    local pick = ui.pick_one(items, 'gradle', function(it)
      return it.name .. string.rep(' ', width - #it.name + 2) .. it.desc
    end)

    if not pick then
      return
    end

    local tasks_str = pick.name

    if tasks_str == 'Type tasks…' then
      tasks_str = ui.input('gradle', s.history[1])
    end

    if not tasks_str then
      return
    end

    if here ~= '' and not tasks_str:find(':', 1, true) then
      local scope = ui.pick_one({ 'This project (' .. here .. ')', 'Whole build' }, 'Run ' .. tasks_str .. ' in')

      if not scope then
        return
      end

      tasks_str = scope == 'Whole build' and tasks_str or M.in_project(tasks_str, here)
    end

    M.run_tasks(p, tasks_str)
  end)
end

function M.rerun()
  local p = settings.current()

  if p then
    local last = settings.settings(p.root).history[1]

    if last then
      M.run_tasks(p, last)
    else
      util.warn('Nothing run yet in this project')
    end
  end
end

return M
