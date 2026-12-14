---@mod java-tools.tools.logging.build dependencies of the logging setup
---
---@brief [[
---The build edits the logging tool makes: the LMAX Disruptor that Log4j2's async loggers
---run on, logstash-logback-encoder for JSON, the Log4j2 starter in place of Spring
---Boot's Logback one. Maven and Gradle both, as line edits that keep the file's own
---formatting. `maven_edits` and `gradle_edits` are pure, `apply` writes the build file.
---@brief ]]

local edit = require('java-tools.tools.maven.edit')
local gradle = require('java-tools.tools.gradle.build')
local pom = require('java-tools.tools.maven.pom')
local pom_edit = require('java-tools.tools.maven.pom.edit')
local xml = require('java-tools.tools.maven.pom.parse')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.logging.Dep
---@field g string
---@field a string
---@field v? string Nil when Spring Boot manages the version.
---@field scope? string Maven scope, `runtime` for a library the code never imports.
---@field conf? string Gradle configuration, `runtimeOnly` by default.

M.DISRUPTOR = { g = 'com.lmax', a = 'disruptor', v = '3.4.4', scope = 'runtime' }
M.LOG4J2_STARTER = { g = 'org.springframework.boot', a = 'spring-boot-starter-log4j2', conf = 'implementation' }
M.LOGSTASH = { g = 'net.logstash.logback', a = 'logstash-logback-encoder', conf = 'implementation' }

local STARTER_LOGGING = 'spring-boot-starter-logging'

---@class java-tools.logging.Ops
---@field add? java-tools.logging.Dep[]
---@field remove? java-tools.logging.Dep[]
---@field swap_logging? boolean Exclude spring-boot-starter-logging from every starter.

---The exclusion lines of `spring-boot-starter-logging`, or the block that holds them.
---@param text string
---@param node java-tools.pom.Node
---@param unit string
---@return java-tools.pom.Edit|nil
local function exclude_from(text, node, unit)
  local excl = xml.child(node, 'exclusions')

  if excl and text:sub(excl.open_s, excl.close_s or excl.open_s):find(STARTER_LOGGING, 1, true) then
    return nil
  end

  local function entry(base)
    return {
      base .. '<exclusion>',
      base .. unit .. '<groupId>org.springframework.boot</groupId>',
      base .. unit .. '<artifactId>' .. STARTER_LOGGING .. '</artifactId>',
      base .. '</exclusion>',
    }
  end

  if excl and excl.close_s then
    local row = pom_edit.pos(text, excl.close_s)

    return { row = row, del = 0, lines = entry(pom_edit.indent_at(text, excl.close_s) .. unit) }
  end

  local base = pom_edit.indent_at(text, node.close_s) .. unit
  local lines = { base .. '<exclusions>' }

  vim.list_extend(lines, entry(base .. unit))
  table.insert(lines, base .. '</exclusions>')

  return { row = pom_edit.pos(text, node.close_s), del = 0, lines = lines }
end

---The edits of `ops` to the text of a pom.xml, and what was already there.
---@param text string
---@param ops java-tools.logging.Ops
---@return java-tools.pom.Edit[] edits, string[] skipped
function M.maven_edits(text, ops)
  local edits, skipped = {}, {}

  for _, dep in ipairs(ops.add or {}) do
    local e, why = pom.add_dependency(text, dep)

    table.insert(e and edits or skipped, e or why)
  end

  for _, dep in ipairs(ops.remove or {}) do
    local e = pom.remove_dependency(text, dep.g, dep.a)

    edits[#edits + 1] = e
  end

  if ops.swap_logging then
    local unit = pom.indent_unit(text)

    for _, d in ipairs(pom.read(text).deps) do
      local starter = d.a:match('^spring%-boot%-starter') and d.a ~= STARTER_LOGGING and not d.a:match('%-log4j2$')
      local e = starter and not d.managed and d.node.close_s and exclude_from(text, d.node, unit)

      edits[#edits + 1] = e or nil
    end
  end

  return edits, skipped
end

---@param kotlin boolean
---@return string[]
local function exclusion_block(kotlin)
  local exclude = kotlin and 'exclude(group = "org.springframework.boot", module = "%s")'
    or "exclude group: 'org.springframework.boot', module: '%s'"

  return { 'configurations.configureEach {', '    ' .. exclude:format(STARTER_LOGGING), '}' }
end

---The edits of `ops` to the lines of a build.gradle or build.gradle.kts.
---@param lines string[]
---@param kotlin boolean
---@param ops java-tools.logging.Ops
---@return java-tools.pom.Edit[] edits, string[] skipped
function M.gradle_edits(lines, kotlin, ops)
  local edits, skipped = {}, {}

  for _, dep in ipairs(ops.add or {}) do
    local notation = dep.g .. ':' .. dep.a .. (dep.v and (':' .. dep.v) or '')
    local e, why = gradle.add(lines, kotlin, dep.conf or 'runtimeOnly', notation)

    table.insert(e and edits or skipped, e or why)
  end

  for _, dep in ipairs(ops.remove or {}) do
    for _, d in ipairs(gradle.deps(lines)) do
      edits[#edits + 1] = d.g == dep.g and d.a == dep.a and gradle.remove(d) or nil
    end
  end

  local text = table.concat(lines, '\n')

  if ops.swap_logging and not text:find(STARTER_LOGGING, 1, true) then
    local block = { '' }

    vim.list_extend(block, exclusion_block(kotlin))
    edits[#edits + 1] = { row = #lines, del = 0, lines = block }
  end

  return edits, skipped
end

---The version Maven Central has for each dependency of `ops.add` that has none and is not
---managed by Spring Boot, so the build always names a version it can resolve.
---@param ops java-tools.logging.Ops
---@param cb fun(ops: java-tools.logging.Ops|nil)
local function with_versions(ops, cb)
  local central = require('java-tools.tools.maven.central')
  local wanted = vim.tbl_filter(function(d)
    return d.latest and not d.v
  end, ops.add or {})

  local function next_one(i)
    local dep = wanted[i]

    if not dep then
      return cb(ops)
    end

    central.latest(dep.g, dep.a, function(version)
      if not version then
        util.error('Could not look up ' .. dep.a .. ' on Maven Central')
        return cb(nil)
      end

      dep.v = version
      next_one(i + 1)
    end)
  end

  next_one(1)
end

---The build file of the project for the current buffer.
---@param root string
---@return string|nil
function M.file(root)
  local p = require('java-tools.core.project').get(root)
  local name = vim.api.nvim_buf_get_name(0)

  return require('java-tools.tools.concurrency.buildfile').nearest(name ~= '' and name or root .. '/x', root, p)
end

---Applies `ops` to the build of the project, looking up versions first.
---@param root string
---@param ops java-tools.logging.Ops
---@param cb? fun(ok: boolean, skipped: string[])
function M.apply(root, ops, cb)
  cb = cb or function() end
  local file = M.file(root)

  if not file then
    util.error('No Maven or Gradle build here')
    return cb(false, {})
  end

  with_versions(ops, function(resolved)
    if not resolved then
      return cb(false, {})
    end

    local edits, skipped

    if file:match('pom%.xml$') then
      edits, skipped = M.maven_edits(edit.text(file), resolved)
    else
      edits, skipped = M.gradle_edits(edit.lines(file), file:match('%.kts$') ~= nil, resolved)
    end

    cb(#edits == 0 or edit.apply(file, edits), skipped)
  end)
end

return M
