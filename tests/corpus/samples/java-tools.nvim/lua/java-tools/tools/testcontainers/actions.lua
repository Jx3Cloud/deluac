---@mod java-tools.tools.testcontainers.actions starting and stopping containers
---
---@brief [[
---`up` starts the containers a test class or a `TestXxxApplication` declares, `down`
---removes the ones this tool started, and `run` runs a `TestXxxApplication` through the
---run tool, which lets Spring Boot start its containers itself.
---@brief ]]

local declared = require('java-tools.tools.testcontainers.declared')
local docker = require('java-tools.tools.testcontainers.docker')
local source = require('java-tools.tools.testcontainers.source')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.tc.Target
---@field name string Class that declares the containers, or the dev application.
---@field containers java-tools.tc.Container[]
---@field app? java-tools.tc.DevApp

---@param root string
---@return string
local function project_name(root)
  return vim.fs.basename(root)
end

---The project of the current buffer.
---@return string
local function current_root()
  local path = vim.api.nvim_buf_get_name(0)

  return require('java-tools.core.jdtls').root(path ~= '' and path or vim.fs.joinpath(vim.fn.getcwd(), 'x'))
end

---Whether the tool may act on a project. Says why when it may not.
---@param root string
---@return boolean
local function allowed(root)
  if not require('java-tools.core.trust').trusted(root) then
    util.error(project_name(root) .. ' is not trusted, so no containers are started. Run :Java trust.')
    return false
  end

  return true
end

---The classes of a project that declare containers, and its dev applications.
---@param decl java-tools.tc.Declared
---@return java-tools.tc.Target[]
function M.targets(decl)
  local by_class = {} ---@type table<string, java-tools.tc.Container[]>
  local targets = {}

  for _, c in ipairs(decl.containers) do
    by_class[c.owner.name] = by_class[c.owner.name] or {}
    table.insert(by_class[c.owner.name], c)
  end

  for _, app in ipairs(decl.apps) do
    local containers = {}

    for _, config in ipairs(app.configs) do
      vim.list_extend(containers, by_class[config] or {})
    end

    table.insert(targets, { name = app.type.name, containers = containers, app = app })
  end

  for class, containers in pairs(by_class) do
    table.insert(targets, { name = class, containers = containers })
  end

  table.sort(targets, function(a, b)
    return a.name < b.name
  end)

  return targets
end

---The target a command is about: the one named, the class of the current buffer, the only
---one there is, or the one picked.
---@param targets java-tools.tc.Target[]
---@param name string|nil
---@param cb fun(target: java-tools.tc.Target)
local function choose(targets, name, cb)
  local wanted = name or vim.fn.expand('%:t:r')

  for _, t in ipairs(targets) do
    if t.name == wanted then
      return cb(t)
    end
  end

  if name then
    return util.error(('No class %s declares containers'):format(name))
  end

  if #targets == 1 then
    return cb(targets[1])
  end

  vim.ui.select(targets, {
    prompt = 'Containers of',
    format_item = function(t)
      return ('%s  (%d containers)'):format(t.name, #t.containers)
    end,
  }, function(t)
    if t then
      cb(t)
    end
  end)
end

---Runs `cb` when Docker answers, or shows the one message that says it doesn't.
---@param cb fun()
local function with_docker(cb)
  docker.check(function(ok, err)
    if ok then
      cb()
    else
      util.error(docker.unreachable(err))
    end
  end)
end

---@param running java-tools.tc.Running
---@return string
local function describe(running)
  local ports = {}

  for container, host in pairs(running.ports) do
    table.insert(ports, ('localhost:%d (%d)'):format(host, container))
  end

  table.sort(ports)

  return ('%s  %s  %s'):format(running.name, running.image, table.concat(ports, ' '))
end

---Waits until each container says it accepts connections, then calls back.
---@param root string
---@param containers java-tools.tc.Container[]
---@param done fun(ready: boolean)
local function wait_all(root, containers, done)
  local pending = #containers
  local all = true

  if pending == 0 then
    return done(true)
  end

  for _, c in ipairs(containers) do
    docker.wait_ready(docker.container_name(root, c.name), c.kind, function(ready)
      all = all and ready
      pending = pending - 1

      if pending == 0 then
        done(all)
      end
    end)
  end
end

---Starts containers one after the other, then calls back with the ones it started.
---@param root string
---@param containers java-tools.tc.Container[]
---@param done fun(started: java-tools.tc.Container[])
local function start_all(root, containers, done)
  local up = {}
  local started = {}

  local function step(i)
    local c = containers[i]

    if not c then
      return done(started)
    end

    local name = docker.container_name(root, c.name)
    local argv, why = docker.run_argv(root, c)

    if up[name] then
      util.notify(name .. ' is already running')
    elseif not argv then
      util.warn(('Skipping %s: %s'):format(c.name, why))
    else
      util.notify(('Starting %s from %s. The first run pulls the image.'):format(name, docker.image(c)))

      return docker.run(argv, function(_, err)
        if err then
          util.error(('Could not start %s: %s'):format(name, err))
        else
          table.insert(started, c)
        end

        step(i + 1)
      end)
    end

    step(i + 1)
  end

  docker.running(root, function(list)
    for _, r in ipairs(list or {}) do
      up[r.name] = true
    end

    step(1)
  end)
end

---Tells where the containers that were just started can be reached.
---@param root string
---@param started java-tools.tc.Container[]
---@param ready boolean Whether they all said they accept connections.
local function report(root, started, ready)
  docker.running(root, function(list)
    local lines = {}

    for _, r in ipairs(list or {}) do
      for _, c in ipairs(started) do
        if r.name == docker.container_name(root, c.name) then
          table.insert(lines, describe(r))
        end
      end
    end

    if #lines > 0 then
      local head = ready and 'Containers are up and ready.' or 'Containers are up, but not all said they are ready yet.'

      util.notify(head .. '\n' .. table.concat(lines, '\n'))
    end
  end)
end

---Starts the containers of a test class or dev application.
---@param args string[] Class name, or none for the current file.
function M.up(args)
  local root = current_root()

  if not allowed(root) then
    return
  end

  local targets = M.targets(declared.of(root))

  if #targets == 0 then
    return util.warn('No containers declared in ' .. project_name(root))
  end

  choose(targets, args[1], function(target)
    if #target.containers == 0 then
      return util.warn(target.name .. ' declares no containers')
    end

    with_docker(function()
      start_all(root, target.containers, function(started)
        source.refresh(root)

        wait_all(root, started, function(ready)
          report(root, started, ready)
        end)
      end)
    end)
  end)
end

---Removes the containers this tool started for the project.
function M.down()
  local root = current_root()

  if not allowed(root) then
    return
  end

  with_docker(function()
    docker.remove(root, function(removed, err)
      source.refresh(root)

      if err then
        util.error('Could not remove containers: ' .. err)
      elseif #removed == 0 then
        util.notify('No containers of ' .. project_name(root) .. ' to remove')
      else
        util.notify('Removed ' .. table.concat(removed, ', '))
      end
    end)
  end)
end

---Runs a `TestXxxApplication` through the run tool.
---@param args string[] Class name, or none for the current file.
function M.run(args)
  local root = current_root()

  if not allowed(root) then
    return
  end

  local apps = vim.tbl_filter(function(t)
    return t.app ~= nil
  end, M.targets(declared.of(root)))

  if #apps == 0 then
    return util.warn('No TestXxxApplication with SpringApplication.from(...).with(...) in ' .. project_name(root))
  end

  choose(apps, args[1], function(target)
    local jdtls = require('java-tools.core.jdtls')
    local client = vim.iter(vim.lsp.get_clients { name = jdtls.NAME }):find(function(c)
      return c.root_dir == root
    end)

    if not client then
      return util.error(target.name .. ' runs on the test classpath that jdtls resolves. Open a Java file first.')
    end

    with_docker(function()
      local cfg = { name = target.name, type = 'spring-boot', main = target.app.type.qualified, runner = 'java' }

      require('java-tools.core.async').run(function()
        require('java-tools.tools.run.process').start(cfg, root)
      end)
    end)
  end)
end

return M
