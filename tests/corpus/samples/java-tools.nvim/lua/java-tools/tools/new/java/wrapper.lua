---@mod java-tools.tools.new.java.wrapper the wrapper of a new project
---
---@brief [[
---Adds `mvnw` or `gradlew` to a new project with the installed Maven or Gradle, so the
---project builds on a machine that has neither. Without the tool there is no wrapper: the
---build files are still complete, and the message says how to add one later.
---@brief ]]

local async = require('java-tools.core.async')
local term = require('java-tools.core.term')
local util = require('java-tools.core.util')

local M = {}

---The command that writes the wrapper, or nil and why there is none.
---@param spec java-tools.new.Spec
---@return string[]|nil cmd
---@return string|nil note
function M.command(spec)
  if spec.tool == 'maven' then
    if vim.fn.executable('mvn') ~= 1 then
      return nil, 'Maven is not installed here, so there is no mvnw. Run `mvn wrapper:wrapper` once Maven is installed.'
    end

    return { 'mvn', '-q', 'wrapper:wrapper' }
  end

  local gradle = require('java-tools.tools.gradle.actions.scaffold').gradle_binary()

  if not gradle then
    return nil, 'Gradle is not installed here, so there is no gradlew. Run `gradle wrapper` once Gradle is installed.'
  end

  return { gradle, 'wrapper', '--quiet', '--no-daemon' }
end

---Writes the wrapper into the project. Runs inside |java-tools.async| `run`.
---@param spec java-tools.new.Spec
---@return boolean made
function M.make(spec)
  local cmd, note = M.command(spec)

  if not cmd then
    util.warn(note)
    return false
  end

  -- Gradle only runs in a folder with a settings file. The real one is written over this one.
  if spec.tool ~= 'maven' then
    local settings = spec.tool == 'gradle-kotlin' and 'settings.gradle.kts' or 'settings.gradle'
    util.write_file(vim.fs.joinpath(spec.dir, settings), ('rootProject.name = "%s"\n'):format(spec.name))
  end

  local code, _, stderr = async.await(function(cb)
    term.background(cmd, spec.dir, cb, 'Wrapper for ' .. spec.name)
  end)

  if code ~= 0 then
    util.warn('The wrapper could not be written, so the project has none:\n' .. stderr:sub(1, 600))
    return false
  end

  return true
end

return M
