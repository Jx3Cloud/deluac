---@mod java-tools.tools.gradle.jvm the JDK that runs Gradle
---
---@brief [[
---Gradle only runs on the Java versions it knows. An old wrapper on the newest JDK
---fails before it imports anything, so jdtls gets a JDK the wrapper can run on:
---the oldest installed one that is at least the project's Java version, or the newest
---one the wrapper supports when none is.
---
---`tools.gradle.java_home` picks one by hand.
---@brief ]]

local version = require('java-tools.core.version')

local M = {}

---The first Gradle that runs on each Java major, from Java 17 on. Java 8 to 16 run
---Gradle up to 8.14.
---See https://docs.gradle.org/current/userguide/compatibility.html
M.GRADLE_FOR_JAVA = {
  [17] = '7.3',
  [18] = '7.5',
  [19] = '7.6',
  [20] = '8.3',
  [21] = '8.5',
  [22] = '8.8',
  [23] = '8.10',
  [24] = '8.14',
  [25] = '9.1',
  [26] = '9.4',
  [27] = '9.8',
}

-- Newest Java any Gradle is known to run on. Newer ones count as unsupported until
-- this table learns about them.
local NEWEST = 27

---Whether a Gradle version runs on a Java major. Majors newer than the table are
---treated as unsupported, so an early-access JDK never runs the build.
---@param gradle string
---@param major integer
---@return boolean
function M.runs_on(gradle, major)
  -- Gradle 9 needs Java 17 to run, older ones Java 8.
  if major < ((version.major(gradle) or 0) >= 9 and 17 or 8) then
    return false
  end

  if major > NEWEST then
    return false
  end

  local need = M.GRADLE_FOR_JAVA[major]

  return not need or version.compare(gradle, need) >= 0
end

---The JDK to run a project's Gradle with, or nil when none installed can.
---@param p java-tools.Project
---@param jdks java-tools.Jdk[] newest first
---@return java-tools.Jdk|nil
function M.pick(p, jdks)
  if not p.gradle_version then
    return jdks[1]
  end

  local wanted = version.java(p.java_version) or 0
  local runnable = vim.tbl_filter(function(j)
    return M.runs_on(p.gradle_version, j.major)
  end, jdks)

  for i = #runnable, 1, -1 do
    if runnable[i].major >= wanted then
      return runnable[i]
    end
  end

  return runnable[1]
end

---JDK home for `java.import.gradle.java.home`.
---@param p java-tools.Project
---@return string|nil
function M.home(p)
  local configured = require('java-tools.config.internal').tool('gradle').java_home

  if configured then
    return vim.fn.expand(configured)
  end

  local jdk = M.pick(p, require('java-tools.core.runtimes').find())
  return jdk and jdk.path
end

return M
