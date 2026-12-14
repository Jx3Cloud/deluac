---@mod java-tools.tools.debug.dap nvim-dap glue
---
---@brief [[
---The `java` adapter: jdtls starts a debug session server and nvim-dap connects to
---its port. Launch configs are completed from jdtls before they start.
---@brief ]]

local config = require('java-tools.config.internal')
local jdtls = require('java-tools.core.jdtls')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---Runs a jdtls command and calls back with the result, erroring loudly.
local function command(name, args, cb)
  jdtls.execute(name, args, function(err, res)
    if err then
      util.error(name .. ': ' .. (err.message or vim.inspect(err)))
      cb(nil)
    else
      cb(res)
    end
  end)
end

---Main classes of the projects jdtls knows.
---@param cb fun(mains: { mainClass: string, projectName: string, filePath?: string }[])
function M.main_classes(cb)
  command('vscode.java.resolveMainClass', {}, function(res)
    cb(res or {})
  end)
end

---Fills in what a launch config leaves out.
---@param cfg table
---@param on_config fun(cfg: table)
function M.enrich(cfg, on_config)
  if cfg.request ~= 'launch' then
    on_config(cfg)
    return
  end

  cfg = vim.deepcopy(cfg)

  local function with_main(next)
    if cfg.mainClass and cfg.projectName then
      return next()
    end

    M.main_classes(function(mains)
      if cfg.mainClass then
        for _, m in ipairs(mains) do
          if m.mainClass == cfg.mainClass then
            cfg.projectName = m.projectName
          end
        end

        cfg.projectName = cfg.projectName or ''
        return next()
      end

      if #mains == 0 then
        util.warn('No main class found. The project may still be importing or have errors.')
        return
      end

      local function chosen(m)
        if m then
          cfg.mainClass = m.mainClass
          cfg.projectName = m.projectName
          next()
        end
      end

      if #mains == 1 then
        chosen(mains[1])
      else
        vim.ui.select(mains, {
          prompt = 'Main class',
          format_item = function(m)
            return m.mainClass .. '  (' .. m.projectName .. ')'
          end,
        }, chosen)
      end
    end)
  end

  with_main(function()
    local left = 2

    local function done()
      left = left - 1

      if left == 0 then
        cfg.cwd = cfg.cwd or (jdtls.client() and jdtls.client().root_dir) or vim.fn.getcwd()
        on_config(cfg)
      end
    end

    if cfg.javaExec then
      done()
    else
      command('vscode.java.resolveJavaExecutable', { cfg.mainClass, cfg.projectName }, function(exe)
        cfg.javaExec = exe or require('java-tools.core.runtimes').server_java()
        done()
      end)
    end

    if cfg.classPaths and cfg.modulePaths then
      done()
    else
      command('vscode.java.resolveClasspath', { cfg.mainClass, cfg.projectName }, function(paths)
        paths = paths or {}
        cfg.modulePaths = cfg.modulePaths or paths[1] or {}
        cfg.classPaths = cfg.classPaths
          or vim.tbl_filter(function(p)
            return vim.uv.fs_stat(p) ~= nil
          end, paths[2] or {})
        done()
      end)
    end
  end)
end

---Registers the adapter and default configurations with nvim-dap.
function M.register()
  local ok, dap = pcall(require, 'dap')

  if not ok or M.registered then
    return
  end

  M.registered = true
  require('java-tools.tools.debug.session').watch()

  -- The output of a program under the debugger goes to the bottom, like a run.
  if dap.defaults.java.terminal_win_cmd == dap.defaults.fallback.terminal_win_cmd then
    dap.defaults.java.terminal_win_cmd = 'botright new'
  end

  dap.adapters.java = function(callback)
    local client = jdtls.client()

    if not client then
      util.error('jdtls is not running, so the debugger cannot start')
      return
    end

    jdtls.execute('vscode.java.startDebugSession', {}, function(err, port)
      if err or not port then
        util.error('Could not start a debug session: ' .. (err and err.message or 'no port'))
        return
      end

      callback { type = 'server', host = '127.0.0.1', port = port, enrich_config = M.enrich }
    end)
  end

  dap.configurations.java = dap.configurations.java or {}

  local have = {}

  for _, c in ipairs(dap.configurations.java) do
    have[c.name] = true
  end

  for _, c in ipairs {
    { type = 'java', request = 'launch', name = 'Java: pick a main class' },
    { type = 'java', request = 'attach', name = 'Java: attach to localhost:5005', hostName = '127.0.0.1', port = 5005 },
  } do
    if not have[c.name] then
      table.insert(dap.configurations.java, c)
    end
  end

  if config.tool('debug').hotswap ~= false then
    vim.api.nvim_create_autocmd('BufWritePost', {
      group = vim.api.nvim_create_augroup('java-tools.debug.hotswap', { clear = true }),
      pattern = '*.java',
      callback = function()
        local session = dap.session()

        if session and session.config and session.config.type == 'java' then
          -- jdtls compiles on save; give it a moment before pushing classes.
          vim.defer_fn(function()
            M.hotswap(true)
          end, 800)
        end
      end,
    })
  end
end

---Debugs a main class picked from the project.
function M.start()
  local file = vim.api.nvim_buf_get_name(0)
  local root = require('java-tools.core.jdtls').root(file)

  if not require('java-tools.core.trust').permit(root, 'Debugging') then
    return
  end

  local ok, dap = pcall(require, 'dap')

  if not ok then
    util.error('Debugging needs nvim-dap')
    return
  end

  M.register()
  dap.run { type = 'java', request = 'launch', name = 'Debug (java-tools)' }
end

---Attaches to a JVM listening for a debugger.
---@param host? string
---@param port? string|integer
function M.attach(host, port)
  local ok, dap = pcall(require, 'dap')

  if not ok then
    util.error('Debugging needs nvim-dap')
    return
  end

  M.register()

  local function go(h, p)
    dap.run {
      type = 'java',
      request = 'attach',
      name = ('Attach %s:%s'):format(h, p),
      hostName = h,
      port = tonumber(p),
      projectName = '',
    }
  end

  if host and port then
    go(host, port)
    return
  end

  ui.prompt({ prompt = 'Attach to host:port ', default = '127.0.0.1:5005' }, function(input)
    if input and input ~= '' then
      local h, p = input:match('^(.-):(%d+)$')
      go(h or '127.0.0.1', p or input)
    end
  end)
end

---Pushes changed classes into the debugged JVM.
---
---Unsaved Java buffers are written first, since jdtls compiles on save and the JVM
---can only get what was compiled. With hot swap on save, the save itself does the swap.
---@param after_save? boolean Called after the save already waited for the build.
function M.hotswap(after_save)
  local ok, dap = pcall(require, 'dap')
  local session = ok and dap.session()

  if not session then
    util.warn('No debug session')
    return
  end

  if not after_save then
    local wrote = false

    for _, buf in ipairs(vim.api.nvim_list_bufs()) do
      if vim.api.nvim_buf_is_loaded(buf) and vim.bo[buf].modified and vim.bo[buf].filetype == 'java' then
        vim.api.nvim_buf_call(buf, function()
          vim.cmd('silent write')
        end)
        wrote = true
      end
    end

    if wrote then
      if config.tool('debug').hotswap == false then
        vim.defer_fn(function()
          M.hotswap(true)
        end, 800)
      end

      return
    end
  end

  session:request('redefineClasses', nil, function(err, res)
    if err then
      util.error('Hot swap failed: ' .. (err.message or vim.inspect(err)))
      return
    end

    local classes = res and res.changedClasses or {}

    if #classes > 0 then
      util.notify('Hot swapped ' .. #classes .. ' class(es)')
    end
  end)
end

return M
