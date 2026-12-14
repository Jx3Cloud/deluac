---@mod java-tools.tools.gradle Gradle
---
---@brief [[
---Gradle without leaving Neovim: a panel of tasks and dependencies, tasks run in a
---terminal with errors in quickfix, Maven Central search to add a dependency (to
---the version catalog when the project has one), upgrades, the resolved
---dependencies and conflicts, offline mode, and `gradle init` for new projects.
---
---Keys are shared with the Maven tool (`mm`, `mr`, `ma`, ...): in a Gradle project
---they run the actions here. See |java-tools.tools.maven|.
---
---The dependency tree is an interactive panel with folds, search, conflict markers
---and a jump to the declaring build file. `:Java gradle effective` shows what Gradle
---resolved for a project: properties, plugins, repositories and the build environment.
---`:Java gradle wrapper [version]` updates the wrapper. Skip tests (`-x test`), the
---build cache and the configuration cache are toggles remembered per project.
---
---In build scripts and version catalogs the Maven tool's build file server gives
---hints on outdated versions with an upgrade action, also on catalog accessors like
---`libs.guava`, completion of coordinates, plugin ids and accessors, and go to
---definition and hover on accessors. Catalogs are gradle/libs.versions.toml and the
---ones settings.gradle(.kts) declares. See |java-tools.tools.gradle.server|.
---
---Actions: `:Java gradle {panel|run|rerun|add|remove|upgrade|dependencies|analyze|
---effective|wrapper|offline|skiptests|buildcache|configcache|reload|module|init}`
---
---Gradle runs on a JDK its wrapper supports, see |java-tools.tools.gradle.jvm|.
---`tools.gradle.java_home` picks one by hand.
---@brief ]]

local function actions()
  return require('java-tools.tools.gradle.actions')
end

local M = {
  desc = 'Gradle: tasks panel, Maven Central, catalogs, upgrades, dependencies',
}

---Tells jdtls which JDK runs Gradle for this project.
---@param java table
---@param root string
function M.settings(java, root)
  local p = require('java-tools.core.project').get(root)

  if p.build ~= 'gradle' then
    return
  end

  local home = require('java-tools.tools.gradle.jvm').home(p)

  if home then
    java.import = java.import or {}
    java.import.gradle = java.import.gradle or {}
    java.import.gradle.java = { home = home }
  end
end

M.actions = {
  panel = {
    desc = 'Gradle panel: tasks and dependencies',
    impl = function()
      require('java-tools.tools.gradle.panel').open()
    end,
  },
  run = {
    desc = 'Run tasks, picked from recent and all tasks or typed',
    impl = function(args)
      actions().run(args)
    end,
    complete = function()
      return require('java-tools.tools.gradle.tasks').complete()
    end,
  },
  rerun = {
    desc = 'Run the last tasks again',
    impl = function()
      actions().rerun()
    end,
  },
  add = {
    desc = 'Search Maven Central and add a dependency',
    impl = function(args)
      actions().add(args)
    end,
  },
  remove = {
    desc = 'Remove dependencies',
    impl = function()
      actions().remove()
    end,
  },
  upgrade = {
    desc = 'Dependencies and catalog entries with newer versions, to upgrade some or all',
    impl = function()
      actions().upgrade()
    end,
  },
  dependencies = {
    desc = 'Resolved dependencies of a configuration, runtimeClasspath by default',
    impl = function(args)
      actions().dependencies(args)
    end,
    complete = function()
      return require('java-tools.tools.gradle.depview').CONFIGURATIONS
    end,
  },
  analyze = {
    desc = 'Artifacts requested with different versions',
    impl = function(args)
      actions().analyze(args)
    end,
  },
  offline = {
    desc = 'Offline mode on/off',
    impl = function()
      actions().toggle_offline()
    end,
  },
  skiptests = {
    desc = 'Skip tests on/off',
    impl = function()
      actions().toggle_skip_tests()
    end,
  },
  buildcache = {
    desc = 'Gradle build cache on/off',
    impl = function()
      actions().toggle_build_cache()
    end,
  },
  configcache = {
    desc = 'Gradle configuration cache on/off',
    impl = function()
      actions().toggle_config_cache()
    end,
  },
  effective = {
    desc = 'The effective build: properties, plugins, repositories, build environment',
    impl = function()
      require('java-tools.tools.gradle.effective').open()
    end,
  },
  wrapper = {
    desc = 'Update the Gradle wrapper, to the latest release or a version',
    impl = function(args)
      require('java-tools.tools.gradle.wrapper').run(args)
    end,
  },
  reload = {
    desc = 'Sync the project in jdtls',
    impl = function()
      actions().reload()
    end,
  },
  module = {
    desc = 'Add another project of the build as a dependency',
    impl = function()
      require('java-tools.tools.gradle.actions').module()
    end,
  },
  init = {
    desc = 'New Java application or library with gradle init',
    impl = function(args)
      actions().init(args[1] == 'library' and 'java-library' or 'java-application')
    end,
    complete = function()
      return { 'application', 'library' }
    end,
  },
}

M.health = function()
  local h = vim.health

  if vim.fn.executable('gradle') == 1 then
    h.ok('gradle on PATH')
  else
    h.info('gradle not on PATH. Projects with ./gradlew still work. `gradle init` needs it: sdk install gradle')
  end
end

return M
