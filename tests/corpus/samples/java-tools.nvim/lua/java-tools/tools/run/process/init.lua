---@mod java-tools.tools.run.process running apps
---
---@brief [[
---Starts a run configuration in a terminal buffer and keeps track of it: pid, port
---(read from the startup log), status and start time. The terminal stays alive when
---its window closes, so `:Java run apps` can show it again.
---@brief ]]

local async = require('java-tools.core.async')
local command = require('java-tools.tools.run.process.command')
local configs = require('java-tools.tools.run.configs')
local jdtls = require('java-tools.core.jdtls')
local spawn = require('java-tools.tools.run.process.spawn')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.run.App
---@field id integer
---@field name string
---@field cfg java-tools.run.Config
---@field root string
---@field job integer|nil
---@field buf integer|nil
---@field pid integer|nil
---@field port integer|nil
---@field quiet? boolean Started by a group, with its log kept hidden.
---@field plain? boolean A source file, which shows its output and its exit and nothing more.
---@field status 'starting'|'running'|'exited'|'failed'
---@field spring_started? boolean Spring logged that the app started.
---@field code integer|nil
---@field started number os.time
---@field cmd string[]
---@field debug boolean|nil

---@type table<integer, java-tools.run.App>
M.apps = {}
local next_id = 0

M.port_in = spawn.port_in
M.show = spawn.show
M.build_command = command.build_command
M.java_command = command.java_command

---@return java-tools.run.App[]
function M.list()
  local list = vim.tbl_values(M.apps)

  table.sort(list, function(a, b)
    return a.id < b.id
  end)

  return list
end

---@param name string
---@return java-tools.run.App|nil
function M.find(name)
  for _, app in pairs(M.apps) do
    if app.name == name and (app.status == 'running' or app.status == 'starting') then
      return app
    end
  end
end

---Shows the log of the app after or before `app` in the same window.
---@param app java-tools.run.App
---@param step integer 1 or -1
function M.cycle(app, step)
  local list = vim.tbl_filter(function(a)
    return a.buf ~= nil and vim.api.nvim_buf_is_valid(a.buf)
  end, M.list())

  for i, a in ipairs(list) do
    if a.id == app.id then
      local nxt = list[(i - 1 + step) % #list + 1]
      vim.api.nvim_win_set_buf(0, nxt.buf)
      vim.cmd('normal! G')
      vim.notify(nxt.name, vim.log.levels.INFO, { title = 'java-tools' })
      return
    end
  end
end

---The jdtls client of a project root. Another project's jdtls can't resolve its
---classpath, so without one the app goes through the build tool.
---@param root string
---@return vim.lsp.Client|nil
function M.client_of(root)
  for _, c in ipairs(vim.lsp.get_clients { name = jdtls.NAME }) do
    if c.root_dir == root then
      return c
    end
  end
end

---Starts a config. Must run inside async.run.
---@param cfg java-tools.run.Config
---@param root string
---@param opts? { debug?: boolean, quiet?: boolean } `quiet` keeps the log hidden.
---@return java-tools.run.App|nil
function M.start(cfg, root, opts)
  opts = opts or {}

  if not require('java-tools.core.trust').permit(root, 'Running ' .. cfg.name) then
    return
  end

  if cfg.type == 'junit' then
    M.start_junit(cfg, root)
    return
  end

  require('java-tools.tools.jvm.lint_on_run').check(cfg, root)

  local running = M.find(cfg.name)

  if running then
    M.stop(running)
    async.sleep(800)
  end

  configs.set_last(root, cfg.name)

  if opts.debug then
    M.debug(cfg, root)
    return
  end

  local client = M.client_of(root)
  local cmd, argfile, cwd

  if cfg.type == 'source' then
    cmd, cwd = require('java-tools.tools.run.source').command(cfg)
  elseif cfg.runner == 'build' or not client then
    cmd = M.build_command(cfg, root)
  else
    if cfg.build_before ~= false and not jdtls.build(client) then
      return
    end

    cmd, argfile = M.java_command(cfg, root, client)
  end

  if not cmd then
    return
  end

  next_id = next_id + 1

  ---@type java-tools.run.App
  local app = {
    id = next_id,
    name = cfg.name,
    cfg = cfg,
    root = root,
    status = cfg.type == 'source' and 'running' or 'starting',
    plain = cfg.type == 'source',
    quiet = opts.quiet,
    started = os.time(),
    cmd = cmd,
  }

  M.apps[app.id] = app

  local env = vim.tbl_extend('force', {}, cfg.env or {})

  if cfg.runner == 'build' and cfg.profiles and cfg.profiles ~= '' then
    env.SPRING_PROFILES_ACTIVE = cfg.profiles
  end

  spawn.spawn(app, env, cwd or cfg.cwd or root, argfile)

  if not opts.quiet then
    M.show(app)
    util.notify('Starting ' .. app.name)
  end

  require('java-tools.tools.run.panel').render()

  return app
end

---Debugs a config through nvim-dap. Must run inside async.run.
---@param cfg java-tools.run.Config
---@param root string
function M.debug(cfg, root)
  if not require('java-tools.core.trust').permit(root, 'Debugging ' .. cfg.name) then
    return
  end

  local session = require('java-tools.tools.debug.session')
  local dap = session.dap()

  if not dap then
    return
  end

  if require('java-tools.core.tools').get('debug') then
    require('java-tools.tools.debug.dap').register()
  end

  local launch

  if cfg.type == 'source' then
    launch = require('java-tools.tools.run.source').debug_config(cfg)
  else
    local vm = require('java-tools.tools.concurrency.preview').extend(root, configs.words(cfg.vm_options))

    launch = {
      type = 'java',
      request = 'launch',
      name = cfg.name,
      mainClass = cfg.main,
      projectName = cfg.project,
      vmArgs = table.concat(vm, ' '),
      args = table.concat(command.program_args(cfg), ' '),
      env = cfg.env,
      cwd = cfg.cwd or root,
      javaExec = command.java_of(cfg, root),
    }
  end

  if launch then
    launch.console = 'integratedTerminal'
    vim.schedule(function()
      dap.run(launch)
    end)
  end
end

---Runs a JUnit config through the test tool.
---@param cfg java-tools.run.Config
---@param root string
function M.start_junit(cfg, root)
  if not cfg.test_class then
    util.warn('This JUnit configuration has no class. Run package tests with :Java test package.')
    return
  end

  local results = require('java-tools.tools.test.results')
  local file = results.file_of(cfg.test_class, root)

  if not file then
    util.warn('Cannot find ' .. cfg.test_class)
    return
  end

  vim.schedule(function()
    vim.cmd.edit(vim.fn.fnameescape(file))

    if cfg.test_method then
      vim.fn.search('\\<' .. cfg.test_method .. '\\s*(')
      require('java-tools.tools.test.runner').run('nearest')
    else
      require('java-tools.tools.test.runner').run('class')
    end
  end)
end

---Stops an app: SIGTERM first so Spring shuts down cleanly, SIGKILL after 5 seconds.
---@param app java-tools.run.App
function M.stop(app)
  if not app.job or app.status == 'exited' or app.status == 'failed' then
    return
  end

  app.stopping = true

  -- SIGTERM lets Spring run its shutdown hooks; the terminal's own stop is a SIGHUP.
  if app.pid then
    pcall(vim.uv.kill, app.pid, 'sigterm')
  else
    vim.fn.jobstop(app.job)
  end

  vim.defer_fn(function()
    if app.status == 'running' or app.status == 'starting' then
      vim.fn.jobstop(app.job)

      if app.pid then
        pcall(vim.uv.kill, app.pid, 'sigkill')
      end
    end
  end, 5000)
end

function M.stop_all()
  for _, app in pairs(M.apps) do
    M.stop(app)
  end
end

---Forgets apps that have exited, wiping their log buffers.
function M.prune()
  for id, app in pairs(M.apps) do
    if app.status == 'exited' or app.status == 'failed' then
      if app.buf and vim.api.nvim_buf_is_valid(app.buf) then
        pcall(vim.api.nvim_buf_delete, app.buf, { force = true })
      end

      M.apps[id] = nil
    end
  end
end

vim.api.nvim_create_autocmd('VimLeavePre', {
  group = vim.api.nvim_create_augroup('java-tools.run.exit', { clear = true }),
  callback = function()
    for _, app in pairs(M.apps) do
      if app.pid and (app.status == 'running' or app.status == 'starting') then
        pcall(vim.uv.kill, app.pid, 'sigterm')
      end
    end
  end,
})

return M
