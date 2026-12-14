---@mod java-tools.tools.gradle.effective the effective Gradle build
---
---@brief [[
---What Maven's effective POM is for a pom, for a Gradle project: one buffer with the
---properties Gradle resolved, the plugins applied, the repositories and the
---`buildEnvironment` (what the build scripts themselves run on).
---
---One Gradle run gathers it all. A small init script adds a task that lists the
---plugins and repositories, and marks where the output of `properties` and
---`buildEnvironment` start.
---@brief ]]

local util = require('java-tools.core.util')

local scripts = require('java-tools.tools.gradle.script')
local settings = require('java-tools.tools.gradle.actions.settings')
local term = require('java-tools.core.term')

local M = {}

M.MARK = '@@section '

local INIT = [[
allprojects { p ->
    p.tasks.register('javaToolsEffective') {
        doLast {
            println '@@section plugins'
            p.plugins.each { println it.getClass().name.replaceAll(/_Decorated$/, '') }
            println '@@section repositories'
            p.repositories.each { r -> println "${r.name}  ${r.hasProperty('url') ? r.url : ''}" }
        }
    }
    p.tasks.matching { it.name in ['properties', 'buildEnvironment'] }.configureEach { t ->
        t.doFirst { println "@@section ${t.name}" }
    }
}
]]

local MAX_VALUE = 160

---Splits the output of the run by the section markers.
---@param stdout string
---@return table<string, string[]>
function M.parse(stdout)
  local sections, current = {}, nil

  for _, line in ipairs(util.lines(stdout)) do
    local name = line:match('^' .. M.MARK .. '(%w+)')

    if name then
      current = {}
      sections[name] = current
    elseif current then
      table.insert(current, line)
    end
  end

  return sections
end

---Lines of a `properties` listing without its banner, long values cut short.
---@param lines string[]
---@return string[]
local function property_lines(lines)
  local out = {}

  for _, line in ipairs(lines) do
    if line:match('^[%w_.]+: ') then
      table.insert(out, #line > MAX_VALUE and (line:sub(1, MAX_VALUE) .. '…') or line)
    end
  end

  return out
end

---Drops blank lines at both ends.
---@param lines string[]
---@return string[]
local function trimmed(lines)
  local from, to = 1, #lines

  while from <= to and lines[from]:match('^%s*$') do
    from = from + 1
  end

  while to >= from and lines[to]:match('^%s*$') do
    to = to - 1
  end

  return vim.list_slice(lines, from, to)
end

---The text of the buffer.
---@param path string project path like `:app`, '' for the root project
---@param sections table<string, string[]>
---@return string[]
function M.render(path, sections)
  local out = { '# Effective Gradle build: ' .. (path == '' and 'root project' or path), '' }

  local function section(title, lines)
    table.insert(out, '## ' .. title)
    table.insert(out, '')
    vim.list_extend(out, #lines > 0 and lines or { '(none)' })
    table.insert(out, '')
  end

  section('Applied plugins', trimmed(sections.plugins or {}))
  section('Repositories', trimmed(sections.repositories or {}))
  section('Resolved properties', property_lines(sections.properties or {}))
  section('Build environment', trimmed(sections.buildEnvironment or {}))

  return out
end

---Opens the effective build of the project the current buffer belongs to.
function M.open()
  local p = settings.current()

  if not p then
    return
  end

  local path = scripts.project_of(p.root, vim.api.nvim_buf_get_name(0))
  local init =
    vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'gradle', 'effective.init.gradle')

  if not pcall(util.write_file, init, INIT) then
    return util.error('Could not write ' .. init)
  end

  local cmd = settings.base(p, true)
  vim.list_extend(cmd, { '--no-configuration-cache', '-I', init })

  for _, task in ipairs { 'javaToolsEffective', 'buildEnvironment', 'properties' } do
    table.insert(cmd, path .. ':' .. task)
  end

  term.background(cmd, p.root, function(code, stdout, stderr)
    if code ~= 0 then
      return util.error('gradle failed:\n' .. (stderr ~= '' and stderr or stdout):sub(1, 1500))
    end

    local name = 'java-tools://gradle-effective/' .. vim.fs.basename(p.root) .. path
    util.scratch(name, M.render(path, M.parse(stdout)), { filetype = 'markdown', split = 'botright vnew' })
  end, 'Resolving the effective build')
end

return M
