---@mod java-tools.tools.maven.actions.store Maven settings store
---
---@brief [[
---The per project settings file the Maven actions share, in
---stdpath('state')/java-tools-maven.json.
---@brief ]]

return require('java-tools.tools.maven.state').new(
  'java-tools-maven.json',
  { offline = false, skip_tests = false, profiles = {}, history = {} },
  'maven'
)
