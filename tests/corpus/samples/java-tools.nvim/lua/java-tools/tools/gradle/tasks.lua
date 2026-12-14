---@mod java-tools.tools.gradle.tasks task names of a build
---
---@brief [[
---The tasks of a Gradle build, read from `gradle tasks --all -q` in the background and
---cached per project in stdpath('cache')/java-tools/gradle. The cache remembers which
---build files it was made from: when one changes, the old list keeps answering while
---a new one is fetched, so completion never waits on Gradle.
---
---Subproject tasks carry their project path, like `:app:bootRun`.
---@brief ]]

local project = require('java-tools.core.project')
local term = require('java-tools.core.term')
local util = require('java-tools.core.util')

local settings = require('java-tools.tools.gradle.actions.settings')

local M = {}

local CACHE = vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'gradle')

M.COMMON = { 'build', 'clean build', 'test', 'bootRun', 'bootJar', 'bootBuildImage', 'assemble', 'check', 'clean' }

---@class java-tools.GradleTask
---@field name string `task`, or `:module:task` in a subproject
---@field group string
---@field desc string

---Task name as Gradle prints it in the list: subproject tasks get a leading colon.
---@param name string
---@return string
local function qualified(name)
  return (name:find(':', 1, true) and name:sub(1, 1) ~= ':') and (':' .. name) or name
end

---Parses `gradle tasks --all` output.
---@param lines string[]
---@return java-tools.GradleTask[]
function M.parse(lines)
  local tasks = {}
  local group

  for i, line in ipairs(lines) do
    local next_line = lines[i + 1] or ''

    if next_line:match('^%-%-%-%-+$') and line:match('tasks$') then
      group = line:gsub(' tasks$', '')
    elseif group and line:match('^[%w:_%-]+') and not line:match('^%-%-') then
      local name, desc = line:match('^([%w:_%-]+)%s+%-%s+(.*)$')
      name = name or line:match('^([%w:_%-]+)%s*$')

      if name and not name:match('^To$') then
        table.insert(tasks, { name = qualified(name), group = group, desc = desc or '' })
      end
    elseif line == '' and group and (lines[i + 1] or ''):match('^Rules$') then
      group = nil
    end
  end

  return tasks
end

---@param p java-tools.Project
---@return string
local function cache_file(p)
  return vim.fs.joinpath(CACHE, vim.fn.sha256(p.root):sub(1, 16) .. '.json')
end

---The cached list of a project and whether it matches the current build files.
---@param p java-tools.Project
---@return java-tools.GradleTask[]|nil tasks, boolean fresh
function M.cached(p)
  local hit = util.json(util.read_file(cache_file(p)))

  if hit and hit.tasks then
    return hit.tasks, hit.stamp == p.stamp
  end

  return nil, false
end

local running = {} ---@type table<string, boolean>

---Lists the tasks with Gradle and caches them.
---@param p java-tools.Project
---@param cb fun(tasks: java-tools.GradleTask[], err: string|nil)
---@param title? string progress title, none for a silent refresh
function M.refresh(p, cb, title)
  local cmd = settings.base(p, true)
  vim.list_extend(cmd, { 'tasks', '--all' })

  running[p.root] = true

  term.background(cmd, p.root, function(code, stdout, stderr)
    running[p.root] = nil

    if code ~= 0 then
      return cb({}, (stderr ~= '' and stderr or stdout):sub(1, 1500))
    end

    local tasks = M.parse(util.lines(stdout))
    pcall(util.write_file, cache_file(p), vim.json.encode { stamp = p.stamp, tasks = tasks })
    cb(tasks)
  end, title)
end

---Tasks of a project, from the cache while it matches the build files.
---@param p java-tools.Project
---@param cb fun(tasks: java-tools.GradleTask[], err: string|nil)
function M.get(p, cb)
  local tasks, fresh = M.cached(p)

  if tasks and fresh then
    return cb(tasks)
  end

  M.refresh(p, cb, 'Listing Gradle tasks')
end

---Whatever tasks are known right now, never waiting. Starts a background refresh when
---the list is missing or older than the build files.
---@param p java-tools.Project
---@return java-tools.GradleTask[]
function M.peek(p)
  local tasks, fresh = M.cached(p)

  if not fresh and not running[p.root] then
    M.refresh(p, function() end)
  end

  return tasks or {}
end

---Task names for command line completion in the project of the current buffer.
---@return string[]
function M.complete()
  local p = project.of()

  if p.build ~= 'gradle' then
    return {}
  end

  local names, seen = {}, {}

  for _, t in ipairs(M.peek(p)) do
    if not seen[t.name] then
      seen[t.name] = true
      table.insert(names, t.name)
    end
  end

  return vim.list_extend(
    names,
    vim.tbl_filter(function(name)
      return not seen[name] and not name:find(' ', 1, true)
    end, M.COMMON)
  )
end

return M
