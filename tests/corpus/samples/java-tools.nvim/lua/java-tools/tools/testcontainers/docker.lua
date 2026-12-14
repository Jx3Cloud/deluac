---@mod java-tools.tools.testcontainers.docker the containers this tool starts
---
---@brief [[
---Starts the containers of a test with plain `docker run`, named `jt-tc-<project>-<name>`
---and labelled with the project root, so they are found again and nothing else is ever
---touched: only containers with that label and name prefix are listed or removed.
---
---Ports are published on 127.0.0.1 with a random host port, like Testcontainers does.
---@brief ]]

local config = require('java-tools.config.internal')
local modules = require('java-tools.tools.testcontainers.modules')
local util = require('java-tools.core.util')

local M = {}

M.LABEL = 'java-tools.testcontainers'
M.PREFIX = 'jt-tc-'

-- How long an answer about the daemon is kept, and how long a failing daemon is left alone.
local REACHABLE_MS = 5000

local reachable ---@type { at: number, ok: boolean, err: string|nil }|nil

---@return string
function M.cmd()
  return config.tool('docker').cmd or 'docker'
end

---The one message shown when Docker can't be used.
---@param err string|nil
---@return string
function M.unreachable(err)
  local why = vim.trim((err or ''):match('[^\n]+') or 'no answer')

  return ('Docker is not reachable (%s). Start the Docker daemon, or set tools.docker.cmd.'):format(why)
end

---Calls back with whether the Docker daemon answers. Answers are kept for a few seconds.
---@param cb fun(ok: boolean, err: string|nil)
function M.check(cb)
  if reachable and vim.uv.now() - reachable.at < REACHABLE_MS then
    return cb(reachable.ok, reachable.err)
  end

  local info = { M.cmd(), 'info', '--format', '{{.ServerVersion}}' }

  local ok, handle = pcall(vim.system, info, { text = true, timeout = 5000 }, function(res)
    vim.schedule(function()
      local up = res.code == 0
      local err = not up and (res.stderr ~= '' and res.stderr or 'exit ' .. res.code) or nil

      reachable = { at = vim.uv.now(), ok = up, err = err }
      cb(up, err)
    end)
  end)

  if not ok then
    reachable = { at = vim.uv.now(), ok = false, err = tostring(handle) }
    cb(false, tostring(handle))
  end
end

---Forgets what was learned about the daemon. For tests.
function M.reset()
  reachable = nil
end

---@param root string
---@param name string
---@return string
function M.container_name(root, name)
  local project = vim.fs.basename(root):gsub('[^%w_.-]', '-')

  return ('%s%s-%s'):format(M.PREFIX, project, (name:gsub('[^%w_.-]', '-'):lower()))
end

---The image a container runs: what the test names, else what its module uses.
---@param c java-tools.tc.Container
---@return string|nil
function M.image(c)
  -- The name sits after the options of `docker run`, so one that starts with a dash would be an option.
  if c.image and c.image:match('^[%w][%w._/:@+-]*$') then
    return c.image
  end

  if c.image and not c.image:find('${', 1, true) then
    return nil
  end

  return c.kind and (c.kind.images[1] .. ':' .. c.kind.tag) or nil
end

---Ports a container listens on: the module's, then the ones the test exposes.
---@param c java-tools.tc.Container
---@return integer[]
function M.ports(c)
  local ports = c.kind and { c.kind.port } or {}

  for _, p in ipairs(c.ports) do
    if not vim.list_contains(ports, p) then
      ports[#ports + 1] = p
    end
  end

  return ports
end

---A local port nothing listens on, picked by the system.
---@return integer|nil
local function free_port()
  local tcp = vim.uv.new_tcp()

  if not tcp then
    return nil
  end

  local ok = tcp:bind('127.0.0.1', 0)
  local addr = ok and tcp:getsockname()
  tcp:close()

  return addr and addr.port or nil
end

---The `docker run` command of a container.
---@param root string
---@param c java-tools.tc.Container
---@return string[]|nil argv, string|nil why
function M.run_argv(root, c)
  local image = M.image(c)
  local ports = M.ports(c)

  if not image then
    return nil, 'its image is not a string in the code'
  end

  local advertised = c.kind and c.kind.advertise and free_port()

  if c.kind and c.kind.advertise and not advertised then
    return nil, 'no free local port for ' .. c.kind.name .. ' to advertise'
  end

  local argv = {
    M.cmd(),
    'run',
    '-d',
    '--name',
    M.container_name(root, c.name),
    '--label',
    M.LABEL .. '=' .. root,
    '--label',
    M.LABEL .. '.kind=' .. (c.kind and c.kind.name or ''),
    '--label',
    M.LABEL .. '.field=' .. c.name,
  }

  for _, p in ipairs(ports) do
    local host = advertised and p == c.kind.port and advertised or ''
    vim.list_extend(argv, { '-p', ('127.0.0.1:%s:%d'):format(host, p) })
  end

  local env = c.kind and modules.env(c.kind, modules.settings(c.kind, c.settings), c.env) or c.env

  if advertised then
    env = vim.tbl_extend('force', env, c.kind.advertise(advertised))
  end
  local names = vim.tbl_keys(env)
  table.sort(names)

  for _, k in ipairs(names) do
    vim.list_extend(argv, { '-e', k .. '=' .. env[k] })
  end

  table.insert(argv, image)

  return argv
end

---Runs a docker command without blocking, calling back on the main loop.
---@param argv string[]
---@param cb fun(out: string|nil, err: string|nil, stderr: string|nil) A command that worked may still write to stderr.
function M.run(argv, cb)
  require('java-tools.core.exec').run(argv, { timeout = 600000 }, function(out, err, stderr)
    cb(out, err and vim.trim(err), stderr)
  end)
end

-- How long a container may take to say it is ready, and how often its log is read.
local READY_TIMEOUT_MS = 180000
local READY_POLL_MS = 500

---Calls back when the log of a container shows its module's ready line, or with false at the timeout.
---Kinds without a ready line are ready at once.
---@param name string
---@param kind java-tools.tc.Kind|nil
---@param cb fun(ready: boolean)
function M.wait_ready(name, kind, cb)
  local ready = kind and kind.ready

  if not ready then
    return cb(true)
  end

  local waited = 0

  local function poll()
    M.run({ M.cmd(), 'logs', name }, function(out, _, stderr)
      local log = (out or '') .. (stderr or '')
      local _, seen = log:gsub(vim.pesc(ready.text), '')

      if seen >= ready.times then
        cb(true)
      elseif waited >= READY_TIMEOUT_MS then
        cb(false)
      else
        waited = waited + READY_POLL_MS
        vim.defer_fn(poll, READY_POLL_MS)
      end
    end)
  end

  poll()
end

---@class java-tools.tc.Running
---@field name string
---@field image string
---@field kind? java-tools.tc.Kind
---@field field string Name of the declaration it came from.
---@field env table<string, string>
---@field ports table<integer, integer> Container port to host port.

---The running containers `docker inspect` described.
---@param data table[]
---@return java-tools.tc.Running[]
local function from_inspect(data)
  local list = {}

  for _, info in ipairs(data) do
    local labels = info.Config.Labels or {}
    local env = {}

    for _, entry in ipairs(info.Config.Env or {}) do
      local k, v = entry:match('^([^=]+)=(.*)$')
      env[k or entry] = v
    end

    local ports = {}

    for spec, bound in pairs(info.NetworkSettings.Ports or {}) do
      if bound and bound[1] then
        ports[tonumber(spec:match('^(%d+)'))] = tonumber(bound[1].HostPort)
      end
    end

    table.insert(list, {
      name = info.Name:gsub('^/', ''),
      image = info.Config.Image,
      kind = modules.by_name(labels[M.LABEL .. '.kind']) or modules.kind(nil, info.Config.Image),
      field = labels[M.LABEL .. '.field'] or '',
      env = env,
      ports = ports,
    })
  end

  table.sort(list, function(a, b)
    return a.name < b.name
  end)

  return list
end

---Containers of a project that this tool started and that are running. Docker answers on
---its own time, so the editor doesn't wait for it.
---@param root string
---@param cb fun(list: java-tools.tc.Running[]|nil, err: string|nil)
function M.running(root, cb)
  local filter = 'label=' .. M.LABEL .. '=' .. root

  M.run({ M.cmd(), 'ps', '--filter', filter, '--format', '{{.Names}}' }, function(names, err)
    if not names then
      return cb(nil, err)
    end

    local argv = { M.cmd(), 'inspect' }

    for name in names:gmatch('%S+') do
      table.insert(argv, name)
    end

    if #argv == 2 then
      return cb {}
    end

    M.run(argv, function(json, ierr)
      local data = json and util.json(json)

      if not data then
        return cb(nil, ierr)
      end

      cb(from_inspect(data))
    end)
  end)
end

---Removes the containers this tool started for a project, running or not.
---@param root string
---@param cb fun(removed: string[], err: string|nil)
function M.remove(root, cb)
  local filter = 'label=' .. M.LABEL .. '=' .. root

  M.run({ M.cmd(), 'ps', '-a', '--filter', filter, '--format', '{{.Names}}' }, function(out, err)
    local names = {}

    for name in (out or ''):gmatch('%S+') do
      if vim.startswith(name, M.PREFIX) then
        table.insert(names, name)
      end
    end

    if not out or #names == 0 then
      return cb({}, err)
    end

    M.run(vim.list_extend({ M.cmd(), 'rm', '-f' }, names), function(_, rm_err)
      cb(not rm_err and names or {}, rm_err)
    end)
  end)
end

return M
