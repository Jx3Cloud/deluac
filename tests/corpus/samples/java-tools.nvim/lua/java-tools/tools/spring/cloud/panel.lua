---@mod java-tools.tools.spring.cloud.panel services panel
---
---@brief [[
---The services of the workspace, one row per microservice:
---name, port, endpoint count and whether it runs. Each one opens to its endpoints,
---its HTTP clients and the topics it sends to or listens on; <CR> jumps to the code.
---
---  r  run the service      s  stop it      l  its log
---  g  start a group        R  refresh
---@brief ]]

local clients = require('java-tools.tools.spring.cloud.clients')
local endpoints = require('java-tools.tools.spring.cloud.endpoints')
local messaging = require('java-tools.tools.spring.cloud.messaging')
local workspace = require('java-tools.tools.spring.cloud.workspace')

local M = {}

---@param path string
---@param row integer
---@param col integer
---@return fun()
local function jump(path, row, col)
  return function()
    vim.cmd.edit(vim.fn.fnameescape(path))
    pcall(vim.api.nvim_win_set_cursor, 0, { row + 1, col })
    vim.cmd('normal! zz')
  end
end

---The app of this session that runs a service.
---@param svc java-tools.cloud.Service
---@return java-tools.run.App|nil
function M.app_of(svc)
  for _, app in ipairs(require('java-tools.tools.run.process').list()) do
    local live = app.status == 'running' or app.status == 'starting'
    local here = app.cfg.cwd == svc.dir or app.root == svc.dir or app.name == svc.name

    if live and here then
      return app
    end
  end
end

---@param svc java-tools.cloud.Service
---@param ws java-tools.cloud.Workspace
---@param topics table
---@return java-tools.panel.Node
local function service_node(svc, ws, topics)
  local eps = endpoints.of(svc)
  local app = M.app_of(svc)
  local state = app and ('  ● ' .. app.status) or ''
  local port = app and app.port or svc.port

  local ep_nodes = vim.tbl_map(function(ep)
    return {
      text = ('%-6s %s'):format(ep.verb, ep.path),
      detail = ep.mapping.type.name .. '.' .. ep.mapping.method.name,
      action = jump(ep.mapping.path_file, ep.mapping.method.row, ep.mapping.method.col),
      data = svc,
    }
  end, eps)

  local client_nodes = vim.tbl_map(function(c)
    local hits, target = clients.targets(ws, c)
    local status = not target and (c.target_ref or '?')
      or (#hits == 0 and (target.name .. ' (no endpoint)') or target.name)

    return {
      text = ('%-6s %s'):format(c.verb, c.path),
      detail = c.iface.name .. '.' .. c.method.name .. ' → ' .. status,
      hl = target and #hits == 0 and 'DiagnosticWarn' or nil,
      action = jump(c.path_file, c.method.row, c.method.col),
      data = svc,
    }
  end, clients.of(svc))

  local topic_nodes = {}

  for topic, entry in pairs(topics) do
    for _, part in ipairs { { 'producers', 'sends' }, { 'consumers', 'listens' } } do
      for _, msg in ipairs(entry[part[1]]) do
        if msg.service == svc then
          table.insert(topic_nodes, {
            text = topic,
            detail = part[2] .. ' · ' .. msg.label .. ' (' .. msg.kind .. ')',
            action = jump(msg.path, msg.row, msg.col),
            data = svc,
          })
        end
      end
    end
  end

  table.sort(topic_nodes, function(a, b)
    return a.text < b.text
  end)

  local children = {}

  for _, group in ipairs {
    { 'Endpoints', ep_nodes },
    { 'Clients', client_nodes },
    { 'Topics', topic_nodes },
  } do
    if #group[2] > 0 then
      table.insert(children, { text = ('%s (%d)'):format(group[1], #group[2]), children = group[2], data = svc })
    end
  end

  return {
    text = svc.name,
    detail = (':%d  %d endpoints%s'):format(port, #eps, state),
    hl = app and 'DiagnosticOk' or nil,
    children = children,
    data = svc,
  }
end

---The service under the cursor: every node of a service carries it.
---@param node java-tools.panel.Node|nil
---@return java-tools.cloud.Service|nil
local function service_from(node)
  return node and node.data
end

---Starts a service as a one-member group, so ports are checked the same way.
---@param where string
---@param svc java-tools.cloud.Service
local function run_service(where, svc)
  local groups = require('java-tools.tools.run.groups')

  require('java-tools.core.async').run(function()
    local saved = groups.get(where, svc.name)
    groups.start(where, saved or { name = svc.name, members = { { name = svc.name, dir = svc.dir, root = svc.root } } })
  end)
end

---Opens the services panel of the workspace `root` belongs to.
---@param root string
function M.open(root)
  local ws = workspace.get(root)

  if #ws.services == 0 then
    require('java-tools.core.util').warn('No Spring Boot service found here')
    return
  end

  require('java-tools.java.panel').open {
    name = 'java-tools://services',
    title = 'Services in ' .. vim.fn.fnamemodify(ws.parent, ':~'),
    width = 64,
    build = function()
      workspace.clear()
      ws = workspace.get(root)
      local topics = messaging.topics(ws)

      return vim.tbl_map(function(svc)
        return service_node(svc, ws, topics)
      end, ws.services)
    end,
    keys = {
      {
        'r',
        'run the service',
        function(node)
          local svc = service_from(node)

          if svc then
            run_service(ws.parent, svc)
          end
        end,
      },
      {
        's',
        'stop the service',
        function(node)
          local svc = service_from(node)
          local app = svc and M.app_of(svc)

          if app then
            require('java-tools.tools.run.process').stop(app)
          end
        end,
      },
      {
        'l',
        'log of the service',
        function(node)
          local svc = service_from(node)
          local app = svc and M.app_of(svc)

          if app then
            require('java-tools.tools.run.process').show(app)
          else
            require('java-tools.core.util').notify((svc and svc.name or 'It') .. ' is not running')
          end
        end,
      },
      {
        'g',
        'start a group',
        function()
          require('java-tools.tools.run.actions').group {}
        end,
      },
    },
  }
end

return M
