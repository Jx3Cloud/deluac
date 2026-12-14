---@mod java-tools.tools.analysis.commands the build commands that run each tool
---
---@brief [[
---Builds the Maven or Gradle command line that runs one analysis tool through the
---project's own build, and says where the report lands afterwards.
---
---  Maven   `clean compile` for Error Prone, `compile spotbugs:spotbugs`,
---          `pmd:pmd`, `checkstyle:check`
---  Gradle  `compileJava`, `spotbugsMain`, `pmdMain`, `checkstyleMain`
---
---A scope narrows the run to one module. Reports are deleted before a run, so one that
---exists afterwards is always fresh.
---@brief ]]

local project = require('java-tools.core.project')
local script = require('java-tools.tools.gradle.script')
local util = require('java-tools.core.util')

local M = {}

local MAVEN_GOALS = {
  errorprone = { 'clean', 'compile' },
  spotbugs = { 'compile', 'spotbugs:spotbugs' },
  pmd = { 'pmd:pmd' },
  checkstyle = { 'checkstyle:check' },
}

local GRADLE_TASKS = {
  errorprone = { 'cleanCompileJava', 'compileJava' },
  spotbugs = { 'spotbugsMain' },
  pmd = { 'pmdMain' },
  checkstyle = { 'checkstyleMain' },
}

---Report of each tool below a module folder. Error Prone has none, it prints.
local REPORTS = {
  maven = {
    spotbugs = 'target/spotbugsXml.xml',
    pmd = 'target/pmd.xml',
    checkstyle = 'target/checkstyle-result.xml',
  },
  gradle = {
    spotbugs = 'build/reports/spotbugs/main.xml',
    pmd = 'build/reports/pmd/main.xml',
    checkstyle = 'build/reports/checkstyle/main.xml',
  },
}

-- SpotBugs' Gradle plugin writes no report unless one is asked for.
local SPOTBUGS_XML = [[
allprojects {
    tasks.configureEach { task ->
        if (task.class.name.startsWith('com.github.spotbugs.snom.SpotBugsTask')) {
            task.reports.maybeCreate('xml').required.set(true)
        }
    }
}
]]

---@class java-tools.analysis.Plan
---@field tool string
---@field cmd string[] The build command.
---@field reports { path: string, dir: string }[] Where reports are written, with the module of each.

---The init script that turns SpotBugs' XML report on, written once.
---@return string path
local function spotbugs_init()
  local cache = vim.fn.stdpath('cache') --[[@as string]]
  local path = vim.fs.joinpath(cache, 'java-tools', 'analysis', 'spotbugs-xml.init.gradle')

  if util.read_file(path) ~= SPOTBUGS_XML then
    util.write_file(path, SPOTBUGS_XML)
  end

  return path
end

---@param tasks string[]
---@param project_path string|nil Gradle project path of the scope, none for the whole build.
---@return string[]
local function qualified(tasks, project_path)
  if not project_path then
    return tasks
  end

  return vim.tbl_map(function(task)
    return project_path .. ':' .. task
  end, tasks)
end

---@param p java-tools.Project
---@param tool string
---@param scope string|nil Module folder, or nil for the whole build.
---@param cmd string[]
local function add_maven(p, tool, scope, cmd)
  vim.list_extend(cmd, { '-B', '--fail-at-end' })

  if scope and scope ~= p.root then
    vim.list_extend(cmd, { '-pl', scope:sub(#p.root + 2) })
  end

  vim.list_extend(cmd, MAVEN_GOALS[tool])
end

---@param p java-tools.Project
---@param tool string
---@param scope string|nil
---@param cmd string[]
local function add_gradle(p, tool, scope, cmd)
  vim.list_extend(cmd, { '--console=plain', '--continue' })

  if tool == 'spotbugs' then
    vim.list_extend(cmd, { '-I', spotbugs_init() })
  end

  local path = scope and script.project_of(p.root, scope .. '/x')

  vim.list_extend(cmd, qualified(GRADLE_TASKS[tool], path))
end

---The plan to run `tool`, or nil when there is no build to run it with.
---@param root string
---@param tool string
---@param modules string[] Every module folder of the build.
---@param scope? string Module folder to narrow the run to.
---@return java-tools.analysis.Plan|nil
function M.plan(root, tool, modules, scope)
  local p = project.get(root)
  local cmd = project.build_cmd(root)

  if not cmd or (p.build ~= 'maven' and p.build ~= 'gradle') then
    return nil
  end

  cmd = vim.deepcopy(cmd)

  if p.build == 'maven' then
    add_maven(p, tool, scope, cmd)
  else
    add_gradle(p, tool, scope, cmd)
  end

  local reports = {}
  local rel = REPORTS[p.build][tool]

  for _, dir in ipairs(rel and (scope and { scope } or modules) or {}) do
    table.insert(reports, { path = vim.fs.joinpath(dir, rel), dir = dir })
  end

  return { tool = tool, cmd = cmd, reports = reports }
end

---Deletes the old reports of a plan, so a run that writes none is noticed.
---@param plan java-tools.analysis.Plan
function M.clear_reports(plan)
  for _, report in ipairs(plan.reports) do
    vim.uv.fs_unlink(report.path)
  end
end

return M
