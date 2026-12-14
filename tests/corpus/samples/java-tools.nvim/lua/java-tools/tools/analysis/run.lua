---@mod java-tools.tools.analysis.run running the tools through the build
---
---@brief [[
---Runs the analysis tools the build configures, one build at a time and without
---blocking the editor, and keeps what each one finds. A project that was never trusted
---is not built unless the user asks and says yes.
---@brief ]]

local commands = require('java-tools.tools.analysis.commands')
local detect = require('java-tools.tools.analysis.detect')
local errorprone = require('java-tools.tools.analysis.errorprone')
local project = require('java-tools.core.project')
local reports = require('java-tools.tools.analysis.reports')
local rules = require('java-tools.tools.analysis.rules')
local store = require('java-tools.tools.analysis.store')
local term = require('java-tools.core.term')
local trust = require('java-tools.core.trust')
local util = require('java-tools.core.util')

local M = {}

local running = {} ---@type table<string, boolean>

---The tail of a build's output, for a message about a run that went wrong.
---@param out string
---@return string
local function tail(out)
  local lines = vim.tbl_filter(function(l)
    return l:find('%S') ~= nil
  end, util.lines(out))

  return table.concat(vim.list_slice(lines, math.max(#lines - 4, 1)), '\n')
end

---What a finished build found.
---@param plan java-tools.analysis.Plan
---@param code integer
---@param out string stdout and stderr
---@return java-tools.analysis.Finding[]|nil findings, string|nil problem
local function collect(plan, code, out)
  if plan.tool == 'errorprone' then
    local found = errorprone.parse(out)

    if #found == 0 and code ~= 0 then
      return nil, 'the build failed before it reported anything'
    end

    return found
  end

  local found, read = {}, 0

  for _, report in ipairs(plan.reports) do
    local text = util.read_file(report.path)

    if text then
      read = read + 1
      vim.list_extend(found, reports[plan.tool](text, report.dir))
    end
  end

  if read == 0 then
    return nil, 'the build wrote no report'
  end

  return found
end

---Runs each plan in turn, then calls `done` with how many findings each tool left.
---@param root string
---@param plans java-tools.analysis.Plan[]
---@param scope string|nil
---@param done fun(counts: table<string, integer>)
local function run_plans(root, plans, scope, done)
  local counts = {}

  local function step(i)
    local plan = plans[i]

    if not plan then
      return done(counts)
    end

    commands.clear_reports(plan)

    term.background(plan.cmd, root, function(code, stdout, stderr)
      local out = stdout .. '\n' .. stderr
      local found, problem = collect(plan, code, out)

      if found then
        store.replace(root, plan.tool, found, scope)
        counts[plan.tool] = #found
      else
        util.warn(vim.trim(('%s: %s (exit %d)\n%s'):format(plan.tool, problem, code, tail(out))))
      end

      step(i + 1)
    end, 'Java analysis: ' .. plan.tool)
  end

  step(1)
end

---@param counts table<string, integer>
---@return string
local function summary(counts)
  local parts = {}

  for _, tool in ipairs(rules.TOOLS) do
    if counts[tool] then
      table.insert(parts, ('%s %d'):format(tool, counts[tool]))
    end
  end

  return #parts > 0 and ('Analysis: ' .. table.concat(parts, ', ')) or 'Analysis found nothing to report'
end

---Runs every tool the build configures.
---@param root string
---@param opts? { scope?: string, auto?: boolean }
---`scope` is a module folder. `auto` is for runs nobody asked for: they skip a project
---that is not trusted and stay quiet.
function M.run(root, opts)
  opts = opts or {}

  if running[root] then
    if not opts.auto then
      util.warn('Analysis is already running')
    end

    return
  end

  local function start()
    local p = project.get(root)
    local configured = detect.tools(p)
    local modules = detect.modules(p)
    local plans = {}

    for _, tool in ipairs(rules.TOOLS) do
      local plan = configured[tool] and commands.plan(root, tool, modules, opts.scope)

      if plan then
        table.insert(plans, plan)
      end
    end

    if #plans == 0 then
      if not opts.auto then
        util.warn('The build configures no analysis tool. :Java analysis setup adds one.')
      end

      return
    end

    running[root] = true

    run_plans(root, plans, opts.scope, function(counts)
      running[root] = nil

      if not opts.auto then
        util.notify(summary(counts))
      end
    end)
  end

  if opts.auto then
    if trust.trusted(root) then
      start()
    end

    return
  end

  trust.check(root, function(trusted)
    if trusted then
      start()
    end
  end)
end

return M
