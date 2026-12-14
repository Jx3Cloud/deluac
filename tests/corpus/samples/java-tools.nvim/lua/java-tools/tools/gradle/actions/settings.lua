---@mod java-tools.tools.gradle.actions.settings Gradle settings
---
---@brief [[
---Per project it remembers offline mode, skipping tests, the build cache, the
---configuration cache and the last tasks run, in stdpath('state')/java-tools-gradle.json,
---and builds the base command line from them.
---@brief ]]

local project = require('java-tools.core.project')

local store = require('java-tools.tools.gradle.actions.store')

local M = {}

M.save_settings = store.save

---@param root string
---@return { offline: boolean, skip_tests: boolean, build_cache: boolean, config_cache: boolean, history: string[] }
M.settings = store.settings

---@param buf? integer
---@return java-tools.Project|nil
M.current = store.current

---@param p java-tools.Project
---@param plain? boolean
---@return string[]
function M.base(p, plain)
  local cmd = project.build_cmd(p.root) or {}

  if plain then
    vim.list_extend(cmd, { '--console=plain', '-q' })
  end

  local s = M.settings(p.root)

  if s.offline then
    table.insert(cmd, '--offline')
  end

  if s.build_cache then
    table.insert(cmd, '--build-cache')
  end

  if s.config_cache then
    table.insert(cmd, '--configuration-cache')
  end

  return cmd
end

---`-x test`, unless skipping is off or the run asks for the test task itself.
---@param s { skip_tests: boolean }
---@param tasks string[] task names of the run
---@return string[]
function M.skip_tests_args(s, tasks)
  local asked = vim.iter(tasks):any(function(t)
    return t == 'test' or t:match(':test$') ~= nil
  end)

  return (s.skip_tests and not asked) and { '-x', 'test' } or {}
end

function M.toggle_offline()
  store.toggle('offline', 'Gradle offline mode')
end

function M.toggle_skip_tests()
  store.toggle('skip_tests', 'Skip tests')
end

function M.toggle_build_cache()
  store.toggle('build_cache', 'Gradle build cache')
end

function M.toggle_config_cache()
  store.toggle('config_cache', 'Gradle configuration cache')
end

return M
