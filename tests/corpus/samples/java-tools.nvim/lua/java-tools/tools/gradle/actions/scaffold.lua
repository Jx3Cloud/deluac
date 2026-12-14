---@mod java-tools.tools.gradle.actions.scaffold Gradle projects
---
---@brief [[
---Finds a Gradle binary and creates new Java applications and libraries with `gradle init`.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local term = require('java-tools.core.term')
local semver = require('java-tools.core.version')

local M = {}

---Gradle on PATH, or the newest one a wrapper already downloaded.
---@return string|nil
function M.gradle_binary()
  if vim.fn.executable('gradle') == 1 then
    return 'gradle'
  end

  local home = vim.env.GRADLE_USER_HOME or vim.fs.joinpath(vim.env.HOME or '', '.gradle')
  local found =
    vim.fn.glob(vim.fs.joinpath(home, 'wrapper', 'dists', 'gradle-*', '*', 'gradle-*', 'bin', 'gradle'), true, true)

  table.sort(found, function(a, b)
    return semver.compare(a:match('gradle%-([%d.]+)/bin') or '0', b:match('gradle%-([%d.]+)/bin') or '0') > 0
  end)

  return found[1]
end

---`gradle init` for a new Java application or library.
---@param kind 'java-application'|'java-library'
function M.init(kind)
  async.run(function()
    local gradle = M.gradle_binary()

    if not gradle then
      util.error('gradle init needs Gradle. Install it with `sdk install gradle`.')
      return
    end

    local name = ui.input('Project name', kind == 'java-library' and 'mylib' or 'myapp')
    local package = name and ui.input('Package', 'com.example.' .. name:gsub('[^%w]', ''):lower())
    local dsl = package and ui.pick_one({ 'kotlin', 'groovy' }, 'Build script DSL')
    local jdk = require('java-tools.core.runtimes').jdk()
    local java = dsl and ui.input('Java version', jdk and tostring(jdk.major) or '21')
    local parent = java and ui.input('Create in folder', vim.fn.getcwd())

    if not parent then
      return
    end

    parent = vim.fn.fnamemodify(vim.fn.expand(parent), ':p'):gsub('/$', '')
    local dest = vim.fs.joinpath(parent, name)

    if util.exists(dest) then
      util.error(dest .. ' already exists')
      return
    end

    vim.fn.mkdir(dest, 'p')

    local cmd = {
      gradle,
      'init',
      '--type',
      kind,
      '--dsl',
      dsl,
      '--test-framework',
      'junit-jupiter',
      '--project-name',
      name,
      '--package',
      package,
      '--no-split-project',
      '--java-version',
      java,
      '--no-incubating',
      '--overwrite',
    }

    term.background(cmd, dest, function(code, stdout, stderr)
      if code ~= 0 then
        util.error('gradle init failed:\n' .. (stderr ~= '' and stderr or stdout):sub(1, 1500))
        return
      end

      require('java-tools.tools.new').open_project(dest)
    end, 'gradle init ' .. name)
  end)
end

return M
