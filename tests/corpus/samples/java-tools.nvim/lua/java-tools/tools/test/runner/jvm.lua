---@mod java-tools.tools.test.runner.jvm the test JVM
---
---@brief [[
---Starts the JVM that runs the tests, opens the socket its runner reports to, and
---starts the same launch under nvim-dap when debugging.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---The java executable for a project: the JDK its build asks for, or the newest one.
---@param root string
---@return string
function M.java_for(root)
  local runtimes = require('java-tools.core.runtimes')
  local wanted = require('java-tools.core.version').java(require('java-tools.core.project').get(root).java_version)
  local jdk = wanted and runtimes.jdk(wanted)

  -- A newer JDK runs code compiled for an older release.
  if not jdk and wanted then
    for _, j in ipairs(runtimes.find()) do
      if j.major >= wanted then
        jdk = j
      end
    end
  end

  jdk = jdk or runtimes.jdk()

  return jdk and jdk.java or 'java'
end

---Replaces the fake `-port` argument with ours.
---@param args string[]
---@param port integer
---@return string[]
function M.with_port(args, port)
  local out = vim.deepcopy(args)

  for i = #out - 1, 1, -1 do
    if out[i] == '-port' then
      out[i + 1] = tostring(port)
      return out
    end
  end

  vim.list_extend(out, { '-port', tostring(port) })

  return out
end

---Writes the classpath into a java @argfile so huge classpaths fit any command line.
---@param args table
---@return string path
function M.argfile(args)
  local lines = {}

  if args.classpath and #args.classpath > 0 then
    table.insert(lines, '-cp')
    table.insert(lines, '"' .. table.concat(args.classpath, util.sep):gsub('\\', '\\\\') .. '"')
  end

  if args.modulepath and #args.modulepath > 0 then
    table.insert(lines, '--module-path')
    table.insert(lines, '"' .. table.concat(args.modulepath, util.sep):gsub('\\', '\\\\') .. '"')
  end

  local path = vim.fn.tempname() .. '.argfile'
  util.write_file(path, table.concat(lines, '\n'))

  return path
end

---Opens the socket the test runner connects to. It listens on loopback only and takes one
---connection.
---@param run java-tools.test.Run
---@return integer|nil port
function M.listen(run)
  local server = vim.uv.new_tcp()

  if not server then
    return nil
  end

  server:bind('127.0.0.1', 0)
  run.server = server

  local results = require('java-tools.tools.test.results')
  local panel_render = util.debounce(50, function()
    require('java-tools.tools.test.panel').render()
  end)

  run.parser = require('java-tools.tools.test.protocol').new(function(kind, r)
    if r and (kind == 'start' or kind == 'end' or kind == 'fail') then
      r.output_from = #run.output

      vim.schedule(function()
        results.mark(r)
        panel_render()
      end)
    end
  end)

  server:listen(1, function(err)
    if err then
      return
    end

    local sock = vim.uv.new_tcp()

    if not sock then
      return
    end

    server:accept(sock)

    -- The runner's protocol has no place for a token. So the first connection is taken as the
    -- runner's and the listener closes at once: a process that connects later finds nothing.
    run.server = nil
    server:close()

    sock:read_start(function(_, chunk)
      if chunk then
        vim.schedule(function()
          run.parser:feed(chunk)
        end)
      else
        sock:close()
      end
    end)
  end)

  return server:getsockname().port
end

---Starts the JVM for a run.
---@param run java-tools.test.Run
---@param args table launch arguments
function M.spawn(run, args, finish)
  local port = M.listen(run)

  if not port then
    util.error('Could not open a socket for the test runner')
    return
  end

  local vm = require('java-tools.tools.concurrency.preview').extend(run.root, vim.deepcopy(args.vmArguments or {}))

  if run.opts.coverage then
    vim.list_extend(vm, require('java-tools.tools.test.coverage').vm_args(run))
  end

  local file = M.argfile(args)
  local cmd = { M.java_for(run.root) }
  vim.list_extend(cmd, vm)
  table.insert(cmd, '@' .. file)
  table.insert(cmd, args.mainClass)
  vim.list_extend(cmd, M.with_port(args.programArguments or {}, port))

  run.cmd = cmd

  local collect = require('java-tools.tools.test.output').collector(run)

  local ok, proc = pcall(vim.system, cmd, {
    cwd = args.workingDirectory or run.root,
    text = true,
    stdout = collect,
    stderr = collect,
  }, function(res)
    os.remove(file)

    vim.schedule(function()
      run.exit_code = res.code
      -- The socket can deliver its last lines after the process exits.
      vim.defer_fn(function()
        finish(run)
      end, 150)
    end)
  end)

  if not ok then
    util.error('Could not start java: ' .. tostring(proc))
    finish(run)
    return
  end

  run.process = require('java-tools.core.children').track(proc)
end

---Debugs through nvim-dap with the same launch.
---@param run java-tools.test.Run
---@param args table
function M.debug(run, args, finish)
  local ok, dap = pcall(require, 'dap')

  if not ok then
    util.error('Debugging tests needs nvim-dap')
    return
  end

  local port = M.listen(run)

  dap.run({
    type = 'java',
    request = 'launch',
    name = 'Debug test',
    mainClass = args.mainClass,
    projectName = args.projectName,
    cwd = args.workingDirectory or run.root,
    classPaths = args.classpath,
    modulePaths = args.modulepath or {},
    vmArgs = table.concat(
      require('java-tools.tools.concurrency.preview').extend(run.root, vim.deepcopy(args.vmArguments or {})),
      ' '
    ),
    args = table.concat(M.with_port(args.programArguments or {}, port --[[@as integer]]), ' '),
    javaExec = M.java_for(run.root),
    noDebug = false,
  }, {
    after = function()
      vim.defer_fn(function()
        finish(run)
      end, 150)
    end,
  })
end

return M
