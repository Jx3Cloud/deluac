---@mod java-tools.tools.docker.actions docker actions

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

local function docker()
  return config.tool('docker').cmd or 'docker'
end

local function root()
  return require('java-tools.core.jdtls').root(vim.api.nvim_buf_get_name(0))
end

local function available()
  if vim.fn.executable(docker()) ~= 1 then
    util.error(docker() .. ' is not installed')
    return false
  end

  return true
end

---Runs a docker command in the project's Docker terminal.
---@param cmd string[]
---@param cwd string
---@param title string
function M.terminal(cmd, cwd, title)
  require('java-tools.core.term').run(cmd, { cwd = cwd, title = 'docker ' .. title, slot = 'docker', quickfix = false })
end

---The compose file of a project, existing or the one to create.
---@param r string
---@return string path, boolean exists
local function compose_file(r)
  for _, name in ipairs { 'compose.yaml', 'compose.yml', 'docker-compose.yml', 'docker-compose.yaml' } do
    local p = vim.fs.joinpath(r, name)

    if util.exists(p) then
      return p, true
    end
  end

  return vim.fs.joinpath(r, 'compose.yaml'), false
end

function M.dockerfile()
  local r = root()
  local path = vim.fs.joinpath(r, 'Dockerfile')

  if util.exists(path) then
    util.warn('Dockerfile already exists')
    vim.cmd.edit(vim.fn.fnameescape(path))
    return
  end

  local project = require('java-tools.core.project').get(r)

  if project.build == 'none' then
    util.warn('No Maven or Gradle build here')
    return
  end

  local templates = require('java-tools.tools.docker.templates')
  util.write_file(path, templates.dockerfile(project))

  local ignore = vim.fs.joinpath(r, '.dockerignore')

  if not util.exists(ignore) then
    util.write_file(ignore, templates.DOCKERIGNORE)
  end

  vim.cmd.edit(vim.fn.fnameescape(path))
  util.notify('Created Dockerfile and .dockerignore')
end

function M.compose()
  local r = root()
  local templates = require('java-tools.tools.docker.templates')
  local names = vim.tbl_keys(templates.SERVICES)
  table.sort(names)

  require('java-tools.core.async').run(function()
    local picked = require('java-tools.core.ui').pick_many(names, 'Services', function(n)
      return ('%-10s %s'):format(n, templates.SERVICES[n].desc)
    end, function()
      return false
    end)

    if not picked or #picked == 0 then
      return
    end

    local path, exists = compose_file(r)
    local text = exists and (util.file_text(path) or '') or ''
    local new = templates.add_services(text, picked)
    local buf = vim.fn.bufnr(path)

    if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
      vim.api.nvim_buf_set_lines(buf, 0, -1, false, util.lines(new))
    else
      util.write_file(path, new)
    end

    vim.cmd.edit(vim.fn.fnameescape(path))

    local project = require('java-tools.core.project').get(r)
    local hint = project.uses.docker_compose and '' or ' Add spring-boot-docker-compose to start them with the app.'
    util.notify('Added ' .. table.concat(picked, ', ') .. ' to ' .. vim.fs.basename(path) .. '.' .. hint)
  end)
end

function M.image()
  local r = root()
  local project = require('java-tools.core.project')
  local cmd = project.build_cmd(r)

  if not cmd then
    util.warn('No Maven or Gradle build here')
    return
  end

  local p = project.get(r)
  vim.list_extend(
    cmd,
    p.build == 'maven' and { 'spring-boot:build-image', '-DskipTests' } or { 'bootBuildImage', '--console=plain' }
  )
  M.terminal(cmd, r, 'image')
end

function M.build()
  if not available() then
    return
  end

  local r = root()

  if not util.exists(vim.fs.joinpath(r, 'Dockerfile')) then
    util.warn('No Dockerfile yet. :Java docker dockerfile creates one.')
    return
  end

  local tag = vim.fs.basename(r):lower():gsub('[^%w._-]', '-') .. ':latest'
  M.terminal({ docker(), 'build', '-t', tag, '.' }, r, 'build')
end

function M.up()
  if not available() then
    return
  end

  local r = root()
  local _, exists = compose_file(r)

  if not exists then
    util.warn('No compose file yet. :Java docker compose adds services.')
    return
  end

  M.terminal({ docker(), 'compose', 'up', '-d' }, r, 'up')
end

function M.down()
  if not available() then
    return
  end

  M.terminal({ docker(), 'compose', 'down' }, root(), 'down')
end

function M.ps()
  if not available() then
    return
  end

  require('java-tools.tools.docker.panel').open(root())
end

return M
