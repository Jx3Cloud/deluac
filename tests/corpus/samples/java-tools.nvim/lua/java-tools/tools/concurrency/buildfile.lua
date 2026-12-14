---@mod java-tools.tools.concurrency.buildfile enabling preview features in a build file
---
---@brief [[
---Edits that turn `--enable-preview` on in the nearest pom.xml or build.gradle(.kts):
---
---  Maven    `maven.compiler.enablePreview` for the compiler (maven-compiler-plugin
---           3.10.1 and later), `argLine` for Surefire and Failsafe, and
---           `spring-boot.run.jvmArguments` for `spring-boot:run`, all as properties
---  Gradle   a block that gives every JavaCompile, Test and JavaExec task the flag
---
---An `argLine` that exists gets the flag added to its value.
---@brief ]]

local preview = require('java-tools.tools.concurrency.preview')

local M = {}

local FLAG = preview.FLAG

---The build file closest to `path`, going up to `root`.
---@param path string
---@param root string
---@param project java-tools.Project
---@return string|nil
function M.nearest(path, root, project)
  local names = project.build == 'maven' and { 'pom.xml' } or { 'build.gradle.kts', 'build.gradle' }

  for dir in vim.fs.parents(path) do
    for _, name in ipairs(names) do
      local candidate = vim.fs.joinpath(dir, name)

      if require('java-tools.core.util').exists(candidate) then
        return candidate
      end
    end

    if dir == root then
      break
    end
  end

  return project.build_files[1]
      and vim.tbl_contains(names, vim.fs.basename(project.build_files[1]))
      and project.build_files[1]
    or nil
end

---Indentation of the line that starts at or before `pos`.
---@param text string
---@param pos integer
---@return string
local function indent_at(text, pos)
  local line_start = text:sub(1, pos - 1):match('.*\n()') or 1
  return text:sub(line_start):match('^[ \t]*')
end

---One level of indentation, from how the project's children are indented.
---@param text string
---@return string
local function unit(text)
  local ind = text:match('\n([ \t]+)<modelVersion>') or text:match('\n([ \t]+)<artifactId>')
  return ind or '    '
end

---@param text string
---@param want { compile: boolean, run: boolean }
---@param boot boolean
---@return table[]
local function maven(text, want, boot)
  local edits, props = {}, {}

  if want.compile then
    props[#props + 1] = 'maven.compiler.enablePreview>true</maven.compiler.enablePreview'
  end

  if want.run then
    local s, body, e = text:match('<argLine>()(.-)()</argLine>')

    if s and not body:find(FLAG, 1, true) then
      local value = vim.trim(body) == '' and FLAG or (body .. ' ' .. FLAG)
      edits[#edits + 1] = { s = s, e = e, text = value }
    elseif not s then
      props[#props + 1] = 'argLine>' .. FLAG .. '</argLine'
    end

    if boot and not text:find('spring-boot.run.jvmArguments', 1, true) then
      props[#props + 1] = 'spring-boot.run.jvmArguments>' .. FLAG .. '</spring-boot.run.jvmArguments'
    end
  end

  if #props == 0 then
    return edits
  end

  local ind = unit(text)
  local lines = {}

  for _, p in ipairs(props) do
    lines[#lines + 1] = ind .. ind .. '<' .. p .. '>'
  end

  local close = text:find('</properties>', 1, true)

  if close then
    local before = indent_at(text, close)
    local line_start = close - #before
    edits[#edits + 1] = { s = line_start, e = line_start, text = table.concat(lines, '\n') .. '\n' }

    return edits
  end

  local block = ind .. '<properties>\n' .. table.concat(lines, '\n') .. '\n' .. ind .. '</properties>\n'
  local _, after_parent = text:find('</parent>[ \t]*\n')
  local _, after_model = text:find('<modelVersion>[^\n]*\n')
  local at = after_parent or after_model

  if at then
    edits[#edits + 1] = { s = at + 1, e = at + 1, text = '\n' .. block }
  else
    local project_close = text:find('</project>', 1, true) or #text + 1
    edits[#edits + 1] = { s = project_close, e = project_close, text = block }
  end

  return edits
end

---@param kotlin boolean
---@param want { compile: boolean, run: boolean }
---@return string
local function gradle(kotlin, want)
  local lines = { '' }

  if kotlin then
    if want.compile then
      lines[#lines + 1] = ('tasks.withType<JavaCompile>().configureEach { options.compilerArgs.add("%s") }'):format(
        FLAG
      )
    end

    if want.run then
      lines[#lines + 1] = ('tasks.withType<Test>().configureEach { jvmArgs("%s") }'):format(FLAG)
      lines[#lines + 1] = ('tasks.withType<JavaExec>().configureEach { jvmArgs("%s") }'):format(FLAG)
    end
  else
    if want.compile then
      lines[#lines + 1] = ("tasks.withType(JavaCompile).configureEach { options.compilerArgs << '%s' }"):format(FLAG)
    end

    if want.run then
      lines[#lines + 1] = ("tasks.withType(Test).configureEach { jvmArgs '%s' }"):format(FLAG)
      lines[#lines + 1] = ("tasks.withType(JavaExec).configureEach { jvmArgs '%s' }"):format(FLAG)
    end
  end

  return table.concat(lines, '\n') .. '\n'
end

---A fix that turns on what the build lacks, in the build file nearest to `path`.
---@param path string
---@param root string
---@return { title: string, edits: table[] }|nil
function M.fix(path, root)
  local project = require('java-tools.core.project').get(root)
  local state = preview.state(project)
  local file = M.nearest(path, root, project)

  if not file or (state.compile and state.run) then
    return nil
  end

  local want = { compile = not state.compile, run = not state.run }
  local text = require('java-tools.core.util').file_text(file) or ''
  local edits

  if project.build == 'maven' then
    edits = maven(text, want, project.spring_boot ~= nil)
  else
    local at = #text + 1
    edits =
      { { s = at, e = at, text = (text:sub(-1) == '\n' and '' or '\n') .. gradle(file:match('%.kts$') ~= nil, want) } }
  end

  for _, e in ipairs(edits) do
    e.path = file
  end

  local what = want.compile and want.run and 'the compiler, tests and the app'
    or (want.compile and 'the compiler' or 'tests and the app')

  return { title = ('Enable preview features for %s in %s'):format(what, vim.fs.basename(file)), edits = edits }
end

return M
