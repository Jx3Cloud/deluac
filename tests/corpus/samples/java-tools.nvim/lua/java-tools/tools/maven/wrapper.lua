---@mod java-tools.tools.maven.wrapper the Maven wrapper
---
---@brief [[
---`:Java maven wrapper [version]` runs `mvn wrapper:wrapper -Dmaven=X` (`./mvnw` when
---the project has one). It shows the version in `.mvn/wrapper/maven-wrapper.properties`
---and the latest release on Maven Central, and warns when the version needs a newer
---JDK than any installed here or is older than the Spring Boot of the project supports.
---The flow is shared with Gradle, see |java-tools.core.wrapper|.
---@brief ]]

local project = require('java-tools.core.project')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local settings = require('java-tools.tools.maven.actions.settings')
local wrapper = require('java-tools.core.wrapper')

local M = {}

---The Maven version in a project's wrapper properties.
---@param root string
---@return string|nil
function M.current(root)
  local props = util.read_file(vim.fs.joinpath(root, '.mvn', 'wrapper', 'maven-wrapper.properties'))
  return props and props:match('apache%-maven%-([%d.]+[%w.%-]*)%-bin%.zip') or nil
end

---Reasons a Maven version is a bad choice for a project.
---@param maven string
---@param majors integer[] Java majors of the installed JDKs, none when unknown
---@param boot string|nil Spring Boot version of the project
---@return string[]
function M.warnings(maven, majors, boot)
  local out = {}
  local java = (version.major(maven) or 0) >= 4 and 17 or 8

  if #majors > 0 and not vim.iter(majors):any(function(major)
    return major >= java
  end) then
    table.insert(
      out,
      ('Maven %s needs Java %d, the newest installed JDK is %d.'):format(maven, java, math.max(unpack(majors)))
    )
  end

  local needs = boot and ((version.major(boot) or 0) >= 3 and '3.6.3' or '3.5.4')

  if needs and version.compare(maven, needs) < 0 then
    table.insert(out, ('Spring Boot %s needs Maven %s or newer.'):format(boot, needs))
  end

  return out
end

---@param args string[] version to use, asked when empty
function M.run(args)
  local p = settings.current()

  if not p then
    return
  end

  wrapper.run({
    name = 'Maven',
    root = p.root,
    current = M.current(p.root),
    latest = function(cb)
      require('java-tools.tools.maven.central').latest('org.apache.maven', 'apache-maven', cb)
    end,
    warnings = function(v)
      local majors = vim.tbl_map(function(jdk)
        return jdk.major
      end, require('java-tools.core.runtimes').find())

      return M.warnings(v, majors, project.get(p.root).spring_boot)
    end,
    command = function(v)
      return vim.list_extend(settings.base(p), { 'wrapper:wrapper', '-Dmaven=' .. v })
    end,
  }, args)
end

return M
