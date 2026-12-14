---@mod java-tools.tools.maven.actions Maven actions
---
---@brief [[
---What the `:Java maven` actions do. Loaded on first use. This module gathers the
---actions of its parts:
---
---  settings   per project settings, the base command line, profiles
---  run        goals in the build terminal, the effective POM
---  tree       dependency tree and version conflicts
---  deps       adding and removing dependencies
---  upgrade    newer releases from Maven Central
---  archetype  new projects from archetypes
---@brief ]]

local M = {}

for _, part in ipairs { 'settings', 'run', 'tree', 'deps', 'upgrade', 'archetype' } do
  for name, value in pairs(require('java-tools.tools.maven.actions.' .. part)) do
    M[name] = value
  end
end

return M
