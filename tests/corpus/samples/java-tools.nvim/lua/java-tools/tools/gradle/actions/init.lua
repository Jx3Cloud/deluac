---@mod java-tools.tools.gradle.actions Gradle actions
---
---@brief [[
---What the `:Java gradle` actions do. Loaded on first use. Shares the terminal,
---Maven Central client and build-file edits with the Maven tool. This module gathers
---the actions of its parts:
---
---  settings  per project settings and the base command line
---  run       tasks in the build terminal, the task list
---  deps      adding and removing dependencies
---  tree      dependency trees and version conflicts
---  upgrade   newer releases from Maven Central
---  scaffold  new projects with `gradle init`
---@brief ]]

local M = {}

for _, part in ipairs { 'settings', 'run', 'deps', 'tree', 'upgrade', 'scaffold' } do
  for name, value in pairs(require('java-tools.tools.gradle.actions.' .. part)) do
    M[name] = value
  end
end

return M
