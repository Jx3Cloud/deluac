---@mod java-tools.tools.new.java new Java projects
---
---@brief [[
---`:Java new java` asks a few questions and writes a plain Java build, the way a careful
---developer would set it up by hand:
---
---  Maven or Gradle   Maven, Gradle with the Kotlin DSL or with the Groovy DSL
---  Shape             an application, a library, an application that uses a library,
---                    or several libraries and applications that use each other
---  Names             group id, base package, project name, the module names
---  Java              one of the installed JDKs, the newest LTS first
---
---Maven gets a parent pom with the modules, the Java release, the plugin versions and a
---`dependencyManagement` for JUnit and the project's modules, and one small pom per module.
---Gradle gets `settings.gradle(.kts)`, a version catalog, `java-library` or `application`
---per module, `project(":lib")` dependencies and, with several modules, one convention
---plugin in `buildSrc` instead of the same block in every module.
---
---Each library has a small class named after it with a test, each application a `Main`
---that calls its libraries with a test. The latest JUnit and Maven plugins come from Maven
---Central, with pinned versions when it cannot be reached. A `.gitignore`, a README, and the
---wrapper from the installed Maven or Gradle are written too.
---@brief ]]

local async = require('java-tools.core.async')
local util = require('java-tools.core.util')

local ask = require('java-tools.tools.new.java.ask')
local extras = require('java-tools.tools.new.java.extras')
local model = require('java-tools.tools.new.java.model')
local sources = require('java-tools.tools.new.java.sources')
local versions = require('java-tools.tools.new.java.versions')
local wrapper = require('java-tools.tools.new.java.wrapper')

local M = {}

---Every file of a project except the README, by path from the project folder.
---@param spec java-tools.new.Spec
---@param found table<string, string> versions
---@return table<string, string>
function M.files(spec, found)
  local writer = require('java-tools.tools.new.java.' .. (spec.tool == 'maven' and 'maven' or 'gradle'))
  local files = vim.tbl_extend('error', sources.files(spec), writer.files(spec, found))
  files['.gitignore'] = extras.gitignore(spec)

  return files
end

---Writes files under a folder.
---@param dir string
---@param files table<string, string>
---@return boolean ok, string|nil err
local function write(dir, files)
  for path, content in pairs(files) do
    if not util.write_file(vim.fs.joinpath(dir, path), content) then
      return false, 'Could not write ' .. vim.fs.joinpath(dir, path)
    end
  end

  return true
end

---Writes the project. Runs inside |java-tools.async| `run`.
---@param spec java-tools.new.Spec
---@return boolean ok, string|nil err
function M.generate(spec)
  local _, err = model.build(spec)

  if err then
    return false, err
  end

  local found = versions.resolve(spec)

  -- The wrapper goes first, so the tool does not evaluate the build it is about to get.
  vim.fn.mkdir(spec.dir, 'p')

  -- The user is writing this build, so it is theirs to run.
  local trust = require('java-tools.core.trust')

  if not trust.trusted(spec.dir) then
    trust.set(spec.dir, true)
  end

  local made = wrapper.make(spec)
  local ok
  ok, err = write(spec.dir, M.files(spec, found))

  if not ok then
    return false, err
  end

  return write(spec.dir, { ['README.md'] = extras.readme(spec, made) })
end

---Asks the questions, writes the project and opens it.
function M.start()
  async.run(function()
    local spec = ask.ask()

    if not spec then
      return
    end

    local ok, err = M.generate(spec)

    if not ok then
      util.error(err)
      return
    end

    require('java-tools.tools.new').open_project(spec.dir)
  end)
end

return M
