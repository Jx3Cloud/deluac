---@mod java-tools.tools.new.java.versions versions for a new project
---
---@brief [[
---The latest stable JUnit and, for Maven, the latest compiler, Surefire and exec plugins
---from Maven Central, asked when the project is made. A version that cannot be fetched
---falls back to a pinned one that is known to work, so a project can be made offline.
---@brief ]]

local async = require('java-tools.core.async')
local version = require('java-tools.core.version')

local M = {}

---Versions used when Maven Central cannot be reached.
M.PINNED = {
  junit = '5.13.4',
  compiler = '3.14.0',
  surefire = '3.5.3',
  exec = '3.5.3',
}

-- JUnit 6 needs Java 17, so a project on an older Java stays on the last 5.x.
local JUNIT_5 = '5.13.4'

local COORDINATES = {
  junit = { 'org.junit', 'junit-bom' },
  compiler = { 'org.apache.maven.plugins', 'maven-compiler-plugin' },
  surefire = { 'org.apache.maven.plugins', 'maven-surefire-plugin' },
  exec = { 'org.codehaus.mojo', 'exec-maven-plugin' },
}

---The latest stable versions of what the build uses. Runs inside |java-tools.async| `run`.
---@param spec java-tools.new.Spec
---@return table<string, string> versions by name, exec only for a Maven project with an application
function M.resolve(spec)
  local wanted = { 'junit' }
  local out = {}

  if spec.tool == 'maven' then
    vim.list_extend(wanted, { 'compiler', 'surefire' })

    if vim.iter(spec.modules):any(function(m)
      return m.kind == 'app'
    end) then
      table.insert(wanted, 'exec')
    end
  end

  for _, key in ipairs(wanted) do
    local g, a = unpack(COORDINATES[key])

    local found = async.await(function(cb)
      require('java-tools.tools.maven.central').latest(g, a, cb)
    end)

    out[key] = found or M.PINNED[key]
  end

  if spec.java < 17 and (version.major(out.junit) or 0) >= 6 then
    out.junit = JUNIT_5
  end

  return out
end

return M
