---@mod java-tools.tools.logging.actions.common what the logging actions share
---
---@brief [[
---The project of the current buffer, where its resources and sources go, the base package, the
---choice between synchronous and asynchronous logging, and writing and opening a file.
---@brief ]]

local project = require('java-tools.core.project')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---@return string root
function M.root()
  return project.root_of(0)
end

---@return java-tools.logging.Facts
function M.facts()
  return require('java-tools.tools.logging.facts').of(M.root())
end

---The folder of the resources of the project.
---@param root string
---@return string
function M.resources(root)
  return project.source_dirs(root, 'resources')[1] or vim.fs.joinpath(root, 'src', 'main', 'resources')
end

---The folder of the Java sources of the project.
---@param root string
---@return string
function M.sources(root)
  return project.source_dirs(root, 'main')[1] or vim.fs.joinpath(root, 'src', 'main', 'java')
end

---The shortest package with a class in it.
---@param root string
---@return string|nil
function M.base_package(root)
  local best

  for _, p in ipairs(require('java-tools.tools.logging.complete').packages(root)) do
    if p:find('.', 1, true) and (not best or #p < #best) then
      best = p
    end
  end

  return best
end

---The first of `names` that exists in the resources of the project.
---@param root string
---@param names string[]
---@return string|nil path
function M.find(root, names)
  for _, dir in ipairs(project.source_dirs(root, 'resources')) do
    for _, name in ipairs(names) do
      local path = vim.fs.joinpath(dir, name)

      if util.exists(path) then
        return path
      end
    end
  end
end

---The logging config file the project has, of its backend.
---@param root string
---@param backend 'logback'|'log4j2'
---@return string|nil path
function M.config(root, backend)
  if backend == 'log4j2' then
    return M.find(root, { 'log4j2-spring.xml', 'log4j2.xml' })
  end

  return M.find(root, { 'logback-spring.xml', 'logback.xml' })
end

---@alias java-tools.logging.Mode 'sync'|'async'|'prod'|'all'

---The choices of the question, by mode.
local CHOICES = {
  logback = {
    { 'sync', 'Synchronous: simplest, nothing is dropped' },
    {
      'async',
      'Asynchronous: lower latency on the request path, a bounded queue that drops TRACE, DEBUG and INFO under load',
    },
    { 'prod', 'Asynchronous in prod only, synchronous while developing' },
  },
  log4j2 = {
    { 'sync', 'Synchronous: simplest, nothing is dropped' },
    {
      'async',
      'Asynchronous loggers: lower latency on the request path, a bounded ring buffer, needs the LMAX Disruptor',
    },
    { 'all', 'Every logger asynchronous, set in log4j2.component.properties, needs the LMAX Disruptor' },
  },
}

---Asks whether to log synchronously or asynchronously. A mode in `preset` skips the question.
---@param backend 'logback'|'log4j2'
---@param preset string|nil
---@param spring boolean
---@return java-tools.logging.Mode|nil
function M.mode(backend, preset, spring)
  local choices = vim.tbl_filter(function(c)
    return spring or c[1] ~= 'prod'
  end, CHOICES[backend])

  for _, c in ipairs(choices) do
    if c[1] == preset then
      return preset
    end
  end

  local picked = ui.pick_one(choices, 'Synchronous or asynchronous logging?', function(c)
    return c[2]
  end)

  return picked and picked[1] or nil
end

---Writes a file and opens it.
---@param path string
---@param text string
function M.create(path, text)
  util.write_file(path, text)
  vim.cmd.edit(vim.fn.fnameescape(path))
end

---Saves the text of a file through its buffer, and reports what changed.
---@param path string
---@param new string
---@param old string
---@return boolean changed
function M.update(path, new, old)
  if new == old then
    return false
  end

  require('java-tools.tools.logging.levels').save(path, new)

  return true
end

return M
