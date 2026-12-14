---@mod java-tools.tools.liquibase.actions.goals Liquibase through Maven or Gradle

local async = require('java-tools.core.async')
local command = require('java-tools.tools.liquibase.actions.command')
local report_mod = require('java-tools.tools.liquibase.actions.report')
local term = require('java-tools.core.term')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---The last report per project root.
---@type table<string, java-tools.liquibase.Report>
M.state = {}

---Change sets that failed or ran in the last update, per root. status only knows
---what is pending, so these come from the update output.
---@type table<string, { failed: table<string, string>, ran: table<string, true> }>
local last_run = {}

---Redraws the changelogs panel when it is open.
local function redraw()
  local buf = vim.fn.bufnr('java-tools://changelogs')

  if buf ~= -1 and vim.b[buf].java_tools_refresh then
    vim.b[buf].java_tools_refresh()
  end
end

---Keeps a finished report and tells whoever waits for it.
---@param root string
---@param report java-tools.liquibase.Report
---@param cb? fun(report: java-tools.liquibase.Report)
local function keep(root, report, cb)
  local last = last_run[root]

  if last then
    for k, reason in pairs(last.failed) do
      -- Still pending means it still fails. Anything else applied since.
      if report.pending[k] or not report.status_ok then
        report.failed[k] = report.failed[k] or reason
      end
    end

    report.ran = last.ran
  end

  M.state[root] = report
  redraw()

  if cb then
    cb(report)
  end
end

---Runs a goal without a window and calls back with what it printed.
---@param root string
---@param goal string
---@param cb fun(output: string[])
---@return boolean started
local function background(root, goal, cb)
  if not require('java-tools.core.trust').allows(root) then
    return false
  end

  local cmd, env, cleanup = command.build(root, goal)

  if not cmd then
    return false
  end

  local function done(out, err)
    cleanup()
    cb(util.lines(out .. '\n' .. err))
  end

  local ok, err = pcall(vim.system, cmd, { cwd = root, text = true, env = env }, function(res)
    vim.schedule(function()
      done(res.stdout or '', res.stderr or '')
    end)
  end)

  if not ok then
    done('', tostring(err))
  end

  return true
end

---Runs status in the background and keeps what it says. status stops at a checksum
---mismatch and says nothing of the other change sets, so the history table, which
---Liquibase reads without checking checksums, fills in for it.
---@param root string
---@param cb? fun(report: java-tools.liquibase.Report)
function M.refresh(root, cb)
  background(root, 'status', function(output)
    local report = report_mod.parse(output)

    if not report_mod.blocked(report) then
      return keep(root, report, cb)
    end

    background(root, 'history', function(rows)
      local _, log = require('java-tools.tools.liquibase.replay').get(root)

      report_mod.with_history(report, report_mod.history(rows), log.changesets)
      keep(root, report, cb)
    end)
  end)
end

---Whether a goal can run: the build needs the plugin, and offers to add it.
---@param root string
---@return boolean
local function ready(root)
  local target = command.target(root)

  if not target then
    util.error('No Maven or Gradle build here')
    return false
  end

  if target.declared then
    return true
  end

  if ui.confirm('This build has no Liquibase plugin. Add it?') then
    require('java-tools.tools.liquibase.actions.setup').add(root, function(ok)
      if ok then
        util.notify(
          'Added the Liquibase plugin. Set LIQUIBASE_COMMAND_PASSWORD for runs outside the editor, and run the goal '
            .. 'again once the build has synced.'
        )
      end
    end)
  end

  return false
end

---Runs a Liquibase goal in the build terminal, then refreshes the state.
---@param root string
---@param goal 'update'|'status'|'validate'|'history'|'updateSQL'|'rollbackCount'|'clearCheckSums'
---@param count? integer For rollbackCount.
function M.run(root, goal, count)
  async.run(function()
    if not ready(root) then
      return
    end

    if
      goal == 'clearCheckSums'
      and not ui.confirm('Clear every checksum in the database? Liquibase recomputes them on the next update.')
    then
      return
    end

    local cmd, env, cleanup = command.build(root, goal, count)

    local job = term.run(cmd --[[@as string[] ]], {
      cwd = root,
      env = env,
      title = 'liquibase ' .. goal,
      quickfix = false,
      on_exit = function(_, lines)
        cleanup()

        if goal == 'update' then
          local run = report_mod.parse(lines)
          last_run[root] = { failed = run.failed, ran = run.ran }
        end

        M.refresh(root, function(report)
          local _, log = require('java-tools.tools.liquibase.replay').get(root)
          util.notify(report_mod.summary(report, log.changesets))
        end)
      end,
    })

    if not job then
      cleanup()
    end
  end)
end

---Asks how many change sets to roll back, then runs rollbackCount.
---@param root string
function M.rollback(root)
  async.run(function()
    local n = tonumber(ui.input('Change sets to roll back', '1') or '')

    if n and n > 0 and ui.confirm(('Roll back the last %d change set(s) in the database?'):format(n)) then
      M.run(root, 'rollbackCount', n)
    end
  end)
end

return M
