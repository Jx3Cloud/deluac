---@mod java-tools.tools.flyway.goals Flyway through Maven or Gradle
---
---@brief [[
---Runs Flyway goals in the module that declares the Flyway plugin, with the
---datasource of application.properties. After each run, info and validate run in
---the background and the migrations panel shows what is applied, pending, failed
---or changed since it was applied.
---@brief ]]

local async = require('java-tools.core.async')
local report_mod = require('java-tools.tools.flyway.report')
local schema_mod = require('java-tools.tools.flyway.schema')
local term = require('java-tools.core.term')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---The last report per project root.
---@type table<string, java-tools.flyway.Report>
M.state = {}

---Failures of the last migrate per root. Postgres rolls a failed migration back, so
---info no longer knows about it and only the migrate output does.
---@type table<string, table<string, string>>
local last_failed = {}

---@class java-tools.flyway.Target
---@field build 'maven'|'gradle'
---@field cmd string
---@field module string|nil Maven module or Gradle project path with the plugin.

---Where a migration plugin runs: the module whose build file declares it, the root
---otherwise. Liquibase uses it too.
---@param root string
---@param maven_marker string text in the pom that declares the plugin
---@param gradle_marker string text in the build script that applies it
---@return java-tools.flyway.Target|nil
function M.plugin_target(root, maven_marker, gradle_marker)
  local project = require('java-tools.core.project')
  local p = project.get(root)
  local cmd = project.build_cmd(root)

  if not cmd then
    return nil
  end

  local marker = p.build == 'maven' and maven_marker or gradle_marker

  for _, f in ipairs(p.build_files) do
    local text = util.read_file(f)

    if text and text:find(marker, 1, true) then
      local dir = vim.fs.dirname(f)

      if p.build == 'maven' then
        return { build = 'maven', cmd = cmd, module = dir ~= root and dir:sub(#root + 2) or nil }
      end

      local path = require('java-tools.tools.gradle.script').project_of(root, f)

      return { build = 'gradle', cmd = cmd, module = path ~= '' and path or nil }
    end
  end

  return { build = p.build, cmd = cmd }
end

---Where Flyway runs.
---@param root string
---@return java-tools.flyway.Target|nil
function M.target(root)
  return M.plugin_target(root, 'flyway-maven-plugin', 'org.flywaydb.flyway')
end

---Datasource settings Flyway needs, when application.properties has plain values.
---@param root string
---@return table<string, string>
local function datasource(root)
  local function prop(flyway_key, spring_key)
    local v = schema_mod.app_property(root, flyway_key) or schema_mod.app_property(root, spring_key)
    return v and not v:find('${', 1, true) and v or nil
  end

  return {
    url = prop('spring.flyway.url', 'spring.datasource.url'),
    user = prop('spring.flyway.user', 'spring.datasource.username'),
    password = prop('spring.flyway.password', 'spring.datasource.password'),
  }
end

---The environment that carries the datasource. Flyway reads `FLYWAY_URL`, `FLYWAY_USER` and
---`FLYWAY_PASSWORD`, so the password never shows in the process list.
---@param root string
---@return table<string, string>
function M.env(root)
  local props = datasource(root)
  local env = {}

  for key, name in pairs { url = 'FLYWAY_URL', user = 'FLYWAY_USER', password = 'FLYWAY_PASSWORD' } do
    env[name] = props[key]
  end

  return env
end

---The command that runs goals, like `{ 'mvnw', '-pl', 'app', 'flyway:info', ... }`. The
---datasource is not in it, see `env`.
---@param root string
---@param target java-tools.flyway.Target
---@param goals string[]
---@return string[]
function M.command(root, target, goals)
  local args = vim.list_slice(target.cmd)

  if target.build == 'maven' then
    if target.module then
      vim.list_extend(args, { '-pl', target.module })
    end

    for _, g in ipairs(goals) do
      table.insert(args, 'flyway:' .. g)
    end

    local locations = vim.tbl_map(function(d)
      return 'filesystem:' .. d
    end, schema_mod.migration_dirs(root))

    if #locations > 0 then
      table.insert(args, '-Dflyway.locations=' .. table.concat(locations, ','))
    end

    if vim.list_contains(goals, 'clean') then
      table.insert(args, '-Dflyway.cleanDisabled=false')
    end

    return args
  end

  for _, g in ipairs(goals) do
    local task = 'flyway' .. util.upper_first(g)
    table.insert(args, target.module and (target.module .. ':' .. task) or task)
  end

  if #goals > 1 then
    table.insert(args, '--continue')
  end

  if vim.list_contains(goals, 'clean') then
    table.insert(args, '-Pflyway.cleanDisabled=false')
  end

  return args
end

---Redraws the migrations panel when it is open.
local function redraw()
  local buf = vim.fn.bufnr('java-tools://migrations')

  if buf ~= -1 and vim.b[buf].java_tools_refresh then
    vim.b[buf].java_tools_refresh()
  end
end

---The build file that turns clean off on purpose, like `<cleanDisabled>true` in a
---pom or `cleanDisabled = true` in a flyway block. Flyway 10 turns clean off by
---default, and only that default is overridden.
---@param root string
---@return string|nil path relative to the root
function M.clean_disabled_in(root)
  for _, f in ipairs(require('java-tools.core.project').get(root).build_files) do
    local text = util.read_file(f) or ''

    if text:match('<cleanDisabled>%s*true%s*</cleanDisabled>') or text:match('cleanDisabled%s*=%s*true') then
      return f:sub(#root + 2)
    end
  end
end

---Runs info and validate in the background and keeps what they say.
---@param root string
---@param cb? fun(report: java-tools.flyway.Report)
function M.refresh(root, cb)
  local target = M.target(root)

  if not target then
    return
  end

  term.background(M.command(root, target, { 'info', 'validate' }), root, function(_, stdout, stderr)
    local report = report_mod.parse(util.lines(stdout .. '\n' .. stderr))
    report.failed = vim.tbl_extend('keep', report.failed, last_failed[root] or {})

    -- A failed migration that later applied is no longer failed.
    for _, r in ipairs(report.rows) do
      if r.state == 'Success' then
        report.failed[r.version] = nil
      end
    end

    M.state[root] = report
    redraw()

    if cb then
      cb(report)
    end
  end, nil, M.env(root))
end

---Runs a goal in the build terminal, then refreshes the state.
---@param root string
---@param goal 'migrate'|'info'|'validate'|'clean'|'repair'|'baseline'
function M.run(root, goal)
  local target = M.target(root)

  if not target then
    util.error('No Maven or Gradle build here')
    return
  end

  async.run(function()
    if goal == 'clean' then
      local disabled = M.clean_disabled_in(root)

      if disabled then
        util.warn(
          ('Flyway clean is turned off by cleanDisabled in %s. Set it to false there to allow clean.'):format(disabled)
        )
        return
      end

      if not ui.confirm('flyway clean drops every object in the schema. Continue?') then
        return
      end
    end

    term.run(M.command(root, target, { goal }), {
      cwd = root,
      env = M.env(root),
      title = 'flyway ' .. goal,
      quickfix = false,
      on_exit = function(_, lines)
        local run = report_mod.parse(lines)

        if goal == 'migrate' then
          last_failed[root] = run.failed
        end

        if run.clean_disabled then
          util.warn('Flyway refused to clean: cleanDisabled is set outside the build files, like in flyway.conf.')
        end

        M.refresh(root, function(report)
          util.notify(report_mod.summary(report))
        end)
      end,
    })
  end)
end

return M
