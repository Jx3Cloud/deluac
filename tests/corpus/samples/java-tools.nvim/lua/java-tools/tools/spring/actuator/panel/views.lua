---@mod java-tools.tools.spring.actuator.panel.views Actuator list views
---
---@brief [[
---The health, env, beans, mappings and loggers views, and the table that maps every view
---name to the function that renders it.
---@brief ]]

local client = require('java-tools.tools.spring.actuator.client')
local panel = require('java-tools.tools.spring.actuator.panel.state')

local draw = panel.draw
local keep = panel.keep
local state = panel.state

local M = {}

local function render_health()
  client.get(state.port, '/health', function(body, err)
    if state.view ~= 'health' then
      return
    end

    state.last_error = err

    if not body then
      draw {}
      return
    end

    local lines = { 'Status: ' .. tostring(body.status) }

    for name, comp in pairs(body.components or {}) do
      table.insert(lines, ('  %-20s %s'):format(name, comp.status))

      for k, val in pairs(comp.details or {}) do
        table.insert(lines, ('      %s: %s'):format(k, type(val) == 'table' and vim.json.encode(val) or tostring(val)))
      end
    end

    draw(lines, { { 0, 8, -1, body.status == 'UP' and 'DiagnosticOk' or 'DiagnosticError' } })
  end)
end

local function render_env()
  client.get(state.port, '/env', function(body, err)
    if state.view ~= 'env' then
      return
    end

    state.last_error = err
    local lines, hls = {}, {}

    for _, src in ipairs(body and body.propertySources or {}) do
      local props = {}

      for k, val in pairs(src.properties or {}) do
        local text = ('    %s = %s'):format(k, tostring(val.value))

        if keep(text) then
          table.insert(props, text)
        end
      end

      if #props > 0 then
        table.sort(props)
        table.insert(lines, src.name)
        table.insert(hls, { #lines - 1, 0, #src.name, 'Title' })
        vim.list_extend(lines, props)
      end
    end

    draw(lines, hls)
  end)
end

local function render_beans()
  client.get(state.port, '/beans', function(body, err)
    if state.view ~= 'beans' then
      return
    end

    state.last_error = err
    local lines = {}

    for _, ctx in pairs(body and body.contexts or {}) do
      local names = vim.tbl_keys(ctx.beans or {})
      table.sort(names)

      for _, name in ipairs(names) do
        local b = ctx.beans[name]
        local text = ('%-50s %s'):format(name, b.type or '')

        if keep(text) then
          table.insert(lines, text)
        end
      end
    end

    draw(lines)
  end)
end

local function render_mappings()
  client.get(state.port, '/mappings', function(body, err)
    if state.view ~= 'mappings' then
      return
    end

    state.last_error = err
    local lines = {}

    for _, ctx in pairs(body and body.contexts or {}) do
      local servlets = vim.tbl_get(ctx, 'mappings', 'dispatcherServlets')
        or vim.tbl_get(ctx, 'mappings', 'dispatcherHandlers')
        or {}

      for _, list in pairs(servlets) do
        for _, m in ipairs(list) do
          local cond = vim.tbl_get(m, 'details', 'requestMappingConditions')
          local handler = vim.tbl_get(m, 'details', 'handlerMethod')

          if cond then
            local methods = table.concat(cond.methods or {}, ',')
            local patterns = table.concat(cond.patterns or {}, ' ')
            local target = handler and (handler.className:match('[^.]+$') .. '.' .. handler.name) or ''
            local text = ('%-8s %-45s %s'):format(methods ~= '' and methods or 'ANY', patterns, target)

            if keep(text) then
              table.insert(lines, text)
            end
          end
        end
      end
    end

    table.sort(lines, function(a, b)
      return a:sub(10) < b:sub(10)
    end)

    draw(lines)
  end)
end

local function render_loggers()
  client.get(state.port, '/loggers', function(body, err)
    if state.view ~= 'loggers' then
      return
    end

    state.last_error = err
    state.rows = {}
    state.levels = body and body.levels or {}
    local names = vim.tbl_keys(body and body.loggers or {})
    table.sort(names)
    local lines, hls = {}, {}

    for _, name in ipairs(names) do
      local l = body.loggers[name]
      local text = ('%-60s %-6s %s'):format(name, l.effectiveLevel or '', l.configuredLevel and '(set)' or '')

      if keep(text) then
        table.insert(lines, text)
        state.rows[#lines] = name

        if l.configuredLevel then
          table.insert(hls, { #lines - 1, 61, 67, 'DiagnosticInfo' })
        end
      end
    end

    draw(lines, hls)
  end)
end

M.RENDER = {
  metrics = require('java-tools.tools.spring.actuator.panel.metrics').render,
  health = render_health,
  env = render_env,
  beans = render_beans,
  mappings = render_mappings,
  loggers = render_loggers,
}

return M
