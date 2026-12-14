---@mod java-tools.tools.docker Docker
---
---@brief [[
---Docker for Spring Boot projects:
---
---  `:Java docker dockerfile`  multi-stage Dockerfile (layered jar, the project's Java) and .dockerignore
---  `:Java docker compose`     add services to compose.yaml: postgres, mysql, redis, kafka, ...
---  `:Java docker image`       build an image with Cloud Native Buildpacks (spring-boot:build-image / bootBuildImage)
---  `:Java docker build`       docker build with the Dockerfile
---  `:Java docker up`          docker compose up -d
---  `:Java docker down`        docker compose down
---  `:Java docker ps`          panel of the project's containers: logs, restart, stop, shell
---
---Commands run in a terminal split. Set `tools.docker.cmd = 'podman'` to use Podman.
---@brief ]]

local function act(name)
  return function(args)
    require('java-tools.tools.docker.actions')[name](args)
  end
end

local M = {
  desc = 'Dockerfile, compose services, images and containers',
}

M.actions = {
  dockerfile = { desc = 'Create a Dockerfile and .dockerignore', impl = act('dockerfile') },
  compose = { desc = 'Add services to compose.yaml', impl = act('compose') },
  image = { desc = 'Build an image with Buildpacks', impl = act('image') },
  build = { desc = 'docker build with the Dockerfile', impl = act('build') },
  up = { desc = 'docker compose up -d', impl = act('up') },
  down = { desc = 'docker compose down', impl = act('down') },
  ps = { desc = 'Containers of this project', impl = act('ps') },
}

local ANY = { 'java', 'jproperties', 'yaml', 'xml', 'dockerfile', 'yaml.docker-compose', 'groovy', 'kotlin' }

M.keys = {
  { 'Df', 'dockerfile', ft = ANY },
  { 'Dc', 'compose', ft = ANY },
  { 'Di', 'image', ft = ANY },
  { 'Db', 'build', ft = ANY },
  { 'Du', 'up', ft = ANY },
  { 'Dd', 'down', ft = ANY },
  { 'Dp', 'ps', ft = ANY },
}

function M.health()
  local cmd = require('java-tools.config.internal').tool('docker').cmd or 'docker'

  if vim.fn.executable(cmd) == 1 then
    vim.health.ok(cmd .. ' found')
  else
    vim.health.warn(cmd .. ' not found. The docker tool needs it.')
  end
end

return M
