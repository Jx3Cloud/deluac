---@mod java-tools.tools.gradle.actions.store Gradle settings store
---
---@brief [[
---The per project settings file the Gradle actions share, in
---stdpath('state')/java-tools-gradle.json: offline mode, skipping tests, the build and
---configuration caches and the history of tasks run.
---@brief ]]

return require('java-tools.tools.maven.state').new(
  'java-tools-gradle.json',
  { offline = false, skip_tests = false, build_cache = false, config_cache = false, history = {} },
  'gradle'
)
