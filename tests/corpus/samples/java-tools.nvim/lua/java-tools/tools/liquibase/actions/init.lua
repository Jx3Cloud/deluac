---@mod java-tools.tools.liquibase.actions changelogs and goals
---
---@brief [[
---What the liquibase tool's keys do: new changelogs, change sets generated from the
---entities, the panel and the goals. Each part lives in its own module here.
---@brief ]]

local async = require('java-tools.core.async')
local exec = require('java-tools.core.exec')
local files = require('java-tools.tools.liquibase.actions.files')
local render = require('java-tools.tools.liquibase.actions.render')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

M.yaml = render.yaml
M.xml = render.xml
M.from_diff = require('java-tools.tools.liquibase.actions.from_diff').from_diff
M.add_include = files.add_include

---The author for new change sets: git's user.name, else $USER. Waits inside `async.run`
---without blocking the editor.
---@param root string
---@return string
function M.author(root)
  local out = async.await(exec.run, { 'git', 'config', 'user.name' }, { cwd = root, timeout = 3000 })
  local name = out and vim.trim(out) or ''

  if name == '' then
    name = vim.env.USER or 'java-tools'
  end

  return name
end

---@param desc? string
function M.new(root, desc)
  async.run(function()
    desc = desc or ui.input('Changelog description')

    if not desc then
      return
    end

    local fmt = files.format(root)
    local set = { id = os.date('%Y%m%d%H%M%S') .. '-1', author = M.author(root), changes = {} }
    local lines

    if fmt == 'xml' then
      lines = M.xml({ set }, true)
      table.insert(lines, #lines - 2, '        ')
    elseif fmt == 'sql' then
      lines = { '--liquibase formatted sql', '', ('--changeset %s:%s'):format(set.author, set.id), '' }
    else
      lines = M.yaml({ set }, true)
      lines[#lines + 1] = '        - '
    end

    files.open_new(root, desc, lines, fmt)
    util.notify('Write the change, then :w. Saving adds it to the master changelog.')
  end)
end

---Writes a change set that brings the changelogs in line with the entities.
---@param root string
function M.generate(root)
  local index = require('java-tools.java.index')

  index.ready(root, function()
    async.run(function()
      local diff = require('java-tools.tools.flyway.diff')
      local schema_mod = require('java-tools.tools.flyway.schema')
      local dialect = schema_mod.dialect(root)
      local model = index.model(root)
      local schema = require('java-tools.tools.liquibase.replay').get(root)
      local changes = diff.diff(model, schema, dialect)

      if #changes == 0 then
        util.notify('The changelogs already match the entities')
        return
      end

      local picked = ui.pick_many(changes, 'Changes for the new change set', function(ch)
        return ('%-16s %s%s'):format(ch.kind:gsub('_', ' '), ch.table, ch.column and ('.' .. ch.column) or '')
      end, function(ch)
        return not ch.destructive
      end)

      if not picked or #picked == 0 then
        return
      end

      local default = #picked == 1 and (picked[1].kind:gsub('_', '-') .. '-' .. picked[1].table) or 'update-schema'
      local desc = ui.input('Change set description', default)

      if not desc then
        return
      end

      local fmt = files.format(root)
      local set = {
        id = os.date('%Y%m%d%H%M%S') .. '-1',
        author = M.author(root),
        changes = M.from_diff(picked, diff.expected(model, dialect)),
      }
      local lines

      if fmt == 'xml' then
        lines = M.xml({ set }, true)
      elseif fmt == 'sql' then
        lines = { '--liquibase formatted sql', '', ('--changeset %s:%s'):format(set.author, set.id) }
        vim.list_extend(lines, diff.render(picked))
      else
        lines = M.yaml({ set }, true)
      end

      files.open_new(root, desc, lines, fmt)
      util.notify('Review the change set, then :w. Saving adds it to the master changelog.')
    end)
  end)
end

---Panel of change sets, by file, with their changes.
---@param root string
function M.panel(root)
  require('java-tools.tools.liquibase.actions.panel').open(root)
end

---Runs a Liquibase command through the build tool in a terminal.
---@param root string
---@param goal string
---@param count? integer
function M.run(root, goal, count)
  require('java-tools.tools.liquibase.actions.goals').run(root, goal, count)
end

---Asks how many change sets to roll back, then runs rollbackCount.
---@param root string
function M.rollback(root)
  require('java-tools.tools.liquibase.actions.goals').rollback(root)
end

return M
