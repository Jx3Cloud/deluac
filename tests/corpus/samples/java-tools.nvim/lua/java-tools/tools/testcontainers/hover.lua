---@mod java-tools.tools.testcontainers.hover hover on a container
---
---@brief [[
---Says what a container declaration starts: its image, the ports it exposes, the Spring
---properties `@ServiceConnection` fills from it, and whether Docker answers now.
---@brief ]]

local docker = require('java-tools.tools.testcontainers.docker')
local modules = require('java-tools.tools.testcontainers.modules')

local M = {}

---@param list string[]
---@return string
local function code_list(list)
  return table.concat(
    vim.tbl_map(function(s)
      return '`' .. s .. '`'
    end, list),
    ', '
  )
end

---The line about Spring properties.
---@param c java-tools.tc.Container
---@param supported boolean|nil
---@return string
local function properties_line(c, supported)
  if not c.kind then
    return 'Spring: no module known for this image, so `@ServiceConnection` has nothing to fill.'
  end

  local names = code_list(modules.property_names(c.kind))

  if c.connection then
    return '`@ServiceConnection` fills ' .. names
  elseif supported == false then
    return 'Spring Boot below 3.1 has no `@ServiceConnection`. Set ' .. names .. ' with a `@DynamicPropertySource`.'
  end

  return 'Add `@ServiceConnection` and Spring Boot fills ' .. names
end

---@param state { ok: boolean, err?: string, running?: java-tools.tc.Running }
---@return string
local function docker_line(state)
  if not state.ok then
    return 'Docker: not reachable. ' .. vim.trim((state.err or ''):match('[^\n]+') or '')
  end

  if not state.running then
    return 'Docker: reachable. Not started by `:Java testcontainers up`.'
  end

  local ports = {}

  for container, host in pairs(state.running.ports) do
    table.insert(ports, ('localhost:%d to %d'):format(host, container))
  end

  table.sort(ports)

  return ('Docker: reachable. `%s` is running on %s.'):format(state.running.name, table.concat(ports, ', '))
end

---The hover text of a container.
---@param c java-tools.tc.Container
---@param supported boolean|nil Whether Spring Boot is 3.1 or newer.
---@param state { ok: boolean, err?: string, running?: java-tools.tc.Running }
---@return string
function M.markdown(c, supported, state)
  local ports = docker.ports(c)
  local image = docker.image(c)

  return table.concat({
    ('**%s** %s'):format(c.class, image and ('`' .. image .. '`') or 'with an image from a constant'),
    '',
    ports[1] and ('Ports: ' .. code_list(vim.tbl_map(tostring, ports))) or 'Ports: none exposed',
    '',
    properties_line(c, supported),
    '',
    docker_line(state),
  }, '\n')
end

---The container whose declaration holds an offset.
---@param containers java-tools.tc.Container[]
---@param offset integer
---@return java-tools.tc.Container|nil
function M.at(containers, offset)
  for _, c in ipairs(containers) do
    local s = math.min(c.s, c.container and c.container.s or c.s, c.connection and c.connection.s or c.s)

    if offset >= s and offset <= c.e then
      return c
    end
  end
end

return M
