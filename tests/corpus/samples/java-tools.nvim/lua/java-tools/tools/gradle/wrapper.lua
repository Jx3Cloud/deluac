---@mod java-tools.tools.gradle.wrapper the Gradle wrapper
---
---@brief [[
---`:Java gradle wrapper [version]` runs
---`./gradlew wrapper --gradle-version X --distribution-type bin`. It shows the wrapper's version and the latest
---release from services.gradle.org first, and warns when the version cannot run on any JDK
---installed here (see |java-tools.tools.gradle.jvm|) or is older than the Spring Boot of
---the project supports.
---@brief ]]

local project = require('java-tools.core.project')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local jvm = require('java-tools.tools.gradle.jvm')
local settings = require('java-tools.tools.gradle.actions.settings')
local wrapper = require('java-tools.core.wrapper')

local M = {}

M.LATEST = 'https://services.gradle.org/versions/current'

-- The oldest Gradle each Spring Boot line supports, newest line first.
local BOOT_NEEDS = { { '4.0', '8.14' }, { '3.4', '7.6.4' }, { '3.0', '7.5' }, { '2.0', '6.8' } }

---The oldest Gradle a Spring Boot version supports.
---@param boot string|nil
---@param gradle string the Gradle being chosen, since Boot 3.4 wants 8.4 on the 8.x line
---@return string|nil
function M.boot_needs(boot, gradle)
  for _, line in ipairs(BOOT_NEEDS) do
    if boot and version.compare(boot, line[1]) >= 0 then
      if line[1] == '3.4' and version.major(gradle) == 8 then
        return '8.4'
      end

      return line[2]
    end
  end
end

---Reasons a Gradle version is a bad choice for a project.
---@param gradle string
---@param majors integer[] Java majors of the installed JDKs, none when unknown
---@param boot string|nil Spring Boot version of the project
---@return string[]
function M.warnings(gradle, majors, boot)
  local out = {}

  local runs = vim.iter(majors):any(function(major)
    return jvm.runs_on(gradle, major)
  end)

  if #majors > 0 and not runs then
    table.insert(out, ('Gradle %s runs on none of the installed JDKs (%s).'):format(gradle, table.concat(majors, ', ')))
  end

  local needs = M.boot_needs(boot, gradle)

  if needs and version.compare(gradle, needs) < 0 then
    table.insert(out, ('Spring Boot %s needs Gradle %s or newer.'):format(boot, needs))
  end

  return out
end

---The latest Gradle release.
---@param cb fun(version: string|nil)
function M.latest(cb)
  util.http(M.LATEST, function(body)
    local info = util.json(body)
    cb(info and info.version or nil)
  end)
end

---@param args string[] version to use, asked when empty
function M.run(args)
  local p = settings.current()

  if not p then
    return
  end

  wrapper.run({
    name = 'Gradle',
    root = p.root,
    current = p.gradle_version,
    latest = M.latest,
    warnings = function(v)
      local majors = vim.tbl_map(function(jdk)
        return jdk.major
      end, require('java-tools.core.runtimes').find())

      return M.warnings(v, majors, project.get(p.root).spring_boot)
    end,
    command = function(v)
      return vim.list_extend(settings.base(p), { 'wrapper', '--gradle-version', v, '--distribution-type', 'bin' })
    end,
  }, args)
end

return M
