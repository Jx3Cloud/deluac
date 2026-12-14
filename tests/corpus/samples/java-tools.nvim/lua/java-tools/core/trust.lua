---@mod java-tools.trust trusting a project before running its build
---
---@brief [[
---Importing a Maven or Gradle build runs code from the project: build scripts, the
---Gradle wrapper it names, annotation processors and jars under lib/. So the first
---time a project opens, java-tools asks whether to trust it.
---
---A trusted project is imported as usual. An untrusted one still gets jdtls for its
---own sources (syntax, navigation, completion) but nothing from its build runs.
---
---Answers are kept per project root. Folders listed in `trusted` never ask, and
---`trusted = true` trusts every project. `:Java trust` changes the answer for the
---current project. A Neovim without a UI, like a script, never asks and trusts.
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

local FILE = vim.fs.joinpath(vim.fn.stdpath('state') --[[@as string]], 'java-tools', 'trust.json')

local BUILD_MARKERS = {
  'pom.xml',
  'build.gradle',
  'build.gradle.kts',
  'settings.gradle',
  'settings.gradle.kts',
  'mvnw',
  'gradlew',
}

local answers ---@type table<string, boolean>|nil
local asking = {} ---@type table<string, fun(trusted: boolean)[]>

---@return table<string, boolean>
local function load()
  answers = answers or util.json(util.read_file(FILE)) or {}
  return answers
end

local function save()
  util.write_file(FILE, vim.json.encode(answers), { private = true })
end

---Whether `root` sits in a folder the user trusts in their config.
---@param root string
---@return boolean
local function configured(root)
  local trusted = config.trusted

  if trusted == true then
    return true
  end

  for _, dir in ipairs(type(trusted) == 'table' and trusted or {}) do
    local d = vim.fs.normalize(vim.fn.expand(dir)):gsub('/$', '')

    if root == d or vim.startswith(root, d .. '/') then
      return true
    end
  end

  return false
end

---The answer for a project, or nil when it was never asked.
---@param root string
---@return boolean|nil
function M.state(root)
  if configured(root) or #vim.api.nvim_list_uis() == 0 then
    return true
  end

  return load()[root]
end

---Whether a project is trusted. Never asks.
---@param root string
---@return boolean
function M.trusted(root)
  return M.state(root) == true
end

---Whether a command may run in a folder: true outside any Java build, and for a build
---only when its project is trusted. The build tools run what the project says, so every
---command that starts one in a project's folder asks here first. Never asks the user.
---@param dir string
---@return boolean
function M.allows(dir)
  if not vim.fs.root(dir, BUILD_MARKERS) then
    return true
  end

  return M.trusted(require('java-tools.core.jdtls.root').root(vim.fs.joinpath(dir, 'x')))
end

---Whether code of the project at `dir` may run, saying so when it may not. Apps, tests,
---debug sessions and compose groups run the project's own code, so they need trust.
---@param dir string
---@param what string What would run, like `Running ShelfApplication`.
---@return boolean
function M.permit(dir, what)
  if M.allows(dir) then
    return true
  end

  require('java-tools.core.util').warn(
    what .. ' runs code from this project, which is not trusted. `:Java trust yes` allows it.'
  )

  return false
end

---Remembers an answer for a project.
---@param root string
---@param trusted boolean
function M.set(root, trusted)
  load()[root] = trusted
  save()
end

---Calls back with whether `root` is trusted, asking once when it was never asked.
---Buffers that open while the question is up wait for the same answer.
---@param root string
---@param cb fun(trusted: boolean)
function M.check(root, cb)
  local known = M.state(root)

  if known ~= nil then
    return cb(known)
  end

  if asking[root] then
    table.insert(asking[root], cb)
    return
  end

  asking[root] = { cb }

  local choices = { 'Trust and import the build', 'Open without running its build' }
  local prompt = ('Trust %s? Importing its build runs code from it.'):format(vim.fs.basename(root))

  vim.ui.select(choices, { prompt = prompt }, function(choice)
    -- Closing the question is not an answer, so it asks again next time.
    local trusted = choice == choices[1]

    if choice then
      M.set(root, trusted)
    end

    local waiting = asking[root]
    asking[root] = nil

    for _, w in ipairs(waiting) do
      w(trusted)
    end
  end)
end

---Turns off what would run code from an untrusted project's build.
---@param java table jdtls `java` settings, changed in place
function M.lock(java)
  java.import = java.import or {}
  java.import.maven = vim.tbl_extend('force', java.import.maven or {}, { enabled = false })
  java.import.gradle = vim.tbl_extend('force', java.import.gradle or {}, {
    enabled = false,
    wrapper = { enabled = false },
    annotationProcessing = { enabled = false },
  })
  java.project = vim.tbl_extend('force', java.project or {}, { referencedLibraries = {} })
end

return M
