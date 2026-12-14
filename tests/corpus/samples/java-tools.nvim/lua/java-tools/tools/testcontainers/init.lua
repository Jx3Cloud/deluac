---@mod java-tools.tools.testcontainers Testcontainers
---
---@brief [[
---Knows the containers a project declares and helps with them. It only wakes up in
---projects that use Testcontainers.
---
---What it reads: `@Container` fields and container `@Bean`s with their images,
---`@ServiceConnection` (Spring Boot 3.1 and newer), `@DynamicPropertySource` methods, and
---a `TestXxxApplication` that runs the app with `SpringApplication.from(...).with(...)`.
---
---Checks, with quick fixes:
---  - `@ServiceConnection` on Spring Boot below 3.1 is an error
---  - a `@DynamicPropertySource` that `@ServiceConnection` could replace is a hint
---  - an image without a tag, or `latest`, is a warning
---  - a `@Container` in a class without `@Testcontainers`, a container without
---    `@Container`, and a `@Container` that is not static are explained
---
---Hover on a container: image, ports, the Spring properties `@ServiceConnection` fills,
---and whether Docker answers.
---
---Actions:
---  `:Java testcontainers up [Class]`  start the containers of a test class or `TestXxxApplication`
---  `:Java testcontainers down`        remove the containers this tool started
---  `:Java testcontainers run [Class]` run a `TestXxxApplication` with its containers
---
---Containers start with plain `docker run`, with the images, default environment and ports
---of their Testcontainers module, named `jt-tc-<project>-<name>` and labelled so they are
---found again. Nothing else is touched. They show up as datasources of the database tool,
---on their mapped port with the module's default credentials. A project has to be trusted.
---Without Docker the actions say so and do nothing.
---@brief ]]

local function act(name)
  return function(args)
    require('java-tools.tools.testcontainers.actions')[name](args)
  end
end

local function provider()
  return require('java-tools.tools.testcontainers.provider')
end

local M = {
  desc = 'Testcontainers: declared containers, checks, start and stop, database datasources',
}

M.server = {
  filetypes = { 'java' },
  hover = function(ctx)
    return provider().hover(ctx)
  end,
  diagnostics = function(ctx)
    return provider().diagnostics(ctx)
  end,
  code_actions = function(ctx, range)
    return provider().code_actions(ctx, range)
  end,
}

M.actions = {
  up = {
    desc = 'Start the containers of a test class or dev application',
    impl = act('up'),
    complete = function()
      return require('java-tools.tools.testcontainers.actions').names()
    end,
  },
  down = { desc = 'Remove the containers this tool started', impl = act('down') },
  run = { desc = 'Run a TestXxxApplication with its containers', impl = act('run') },
}

M.keys = {
  { 'Tu', 'up' },
  { 'Td', 'down' },
  { 'Tr', 'run' },
}

function M.setup()
  require('java-tools.tools.testcontainers.source').register()
end

function M.health()
  local docker = require('java-tools.tools.testcontainers.docker')
  local answer

  docker.check(function(ok, err)
    answer = { ok = ok, err = err }
  end)

  vim.wait(6000, function()
    return answer ~= nil
  end, 20)

  if answer and answer.ok then
    vim.health.ok(docker.cmd() .. ' answers')
  else
    vim.health.warn(docker.unreachable(answer and answer.err))
  end
end

return M
