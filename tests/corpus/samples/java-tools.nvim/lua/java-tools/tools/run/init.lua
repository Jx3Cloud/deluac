---@mod java-tools.tools.run run configurations
---
---@brief [[
---Run configurations: main class, VM options, program arguments,
---environment variables, active Spring profiles, working directory, JDK and
---"build before launch". Configurations in .idea/workspace.xml and
---.idea/runConfigurations are imported the first time you run.
---
---Apps start with java directly, with the classpath jdtls already resolved, so they
---start in about a second. Set `runner: build` in a config to go through
---`mvn spring-boot:run` or `gradle bootRun` instead.
---
---`:Java run run` on a Java file that no Maven or Gradle build owns runs that file with
---the Java version it needs: a compact source file or an instance main on Java 21 and newer
---(a preview flag before 25), files of its directory it uses on Java 22 and newer, or javac
---into the cache on older JDKs. The JDK that runs it is chosen from the file's features.
---
---Run and debug from the code, like a play button: every main shows "Run" and "Debug" code
---lenses (`public static void main(String[])`, an instance or no-arg main where the project's
---Java allows it, the main of a compact source file, and a `@SpringBootApplication` class on
---its class line). Run starts at once with no picker, in the configuration saved for that
---main or a new one, and opens the output in a terminal split at the bottom while the cursor
---stays in the code. The next run of the app takes the split over. Debug starts the same target
---under nvim-dap (see `java-tools.tools.debug`) and says nvim-dap is needed when it is missing.
---
---The lenses sit at the end of the line, `▶ Run  Debug`, so the code never moves (see
---`java-tools.lens`). A click on one runs it. `ui.lenses` and `:Java ui lenses` switch them.
---
---Actions, keys under the prefix:
---  `:Java run play`          x p  run the main under the cursor or of this file
---  `:Java run play_debug`    x P  debug it
---  `:Java run run [name]`    run a config, or pick one; main classes appear too
---  `:Java run debug [name]`  the same in the debugger
---  `:Java run last`          run the last config again
---  `:Java run stop`          stop an app
---  `:Java run restart`       restart the last app
---  `:Java run edit [name]`   edit a config in a buffer, :w saves it
---  `:Java run new`           new config from a main class
---  `:Java run delete`        delete a config
---  `:Java run apps`          panel of running apps (logs, stop, restart, metrics)
---  `:Java run log`           log of the last app; ]a and [a switch to the other apps
---  `:Java run import`        import .idea configurations again
---  `:Java run group [name]`  start a group of services: compose services first, then
---                            each service with its profiles, env and port, after a
---                            check that no port is taken
---  `:Java run group_stop`    stop a group
---  `:Java run group_edit`    edit a group in a buffer, :w saves it
---@brief ]]

local function act(fn)
  return function(args)
    require('java-tools.tools.run.actions')[fn](args)
  end
end

local function complete_configs()
  local ok, list = pcall(function()
    return require('java-tools.tools.run.actions').names()
  end)

  return ok and list or {}
end

local function complete_groups()
  local ok, list = pcall(function()
    return require('java-tools.tools.run.actions').group_names()
  end)

  return ok and list or {}
end

local M = {
  desc = 'Run configurations, running apps and their logs',
}

function M.bundles()
  -- resolveMainClass and resolveClasspath live in the debug bundle.
  return require('java-tools.core.install').java_extensions('java_debug')
end

M.actions = {
  play = { desc = 'Run the main under the cursor', impl = act('play') },
  play_debug = { desc = 'Debug the main under the cursor', impl = act('play_debug') },
  run = { desc = 'Run a configuration or main class', impl = act('run'), complete = complete_configs },
  debug = { desc = 'Debug a configuration or main class', impl = act('debug'), complete = complete_configs },
  last = { desc = 'Run the last configuration again', impl = act('last') },
  stop = { desc = 'Stop a running app', impl = act('stop') },
  restart = { desc = 'Restart the last app', impl = act('restart') },
  edit = { desc = 'Edit a run configuration', impl = act('edit'), complete = complete_configs },
  new = { desc = 'New run configuration', impl = act('new') },
  delete = { desc = 'Delete a run configuration', impl = act('delete'), complete = complete_configs },
  apps = { desc = 'Panel of running apps', impl = act('apps') },
  log = { desc = 'Log of the last app', impl = act('log') },
  import = { desc = 'Import run configurations from .idea', impl = act('import') },
  group = { desc = 'Start a group of services', impl = act('group'), complete = complete_groups },
  group_stop = { desc = 'Stop a group of services', impl = act('group_stop'), complete = complete_groups },
  group_edit = { desc = 'Edit or create a group of services', impl = act('group_edit'), complete = complete_groups },
}

-- Running and stopping work from any project file, not only Java.
local ANY = { 'java', 'jproperties', 'yaml', 'xml', 'html', 'sql', 'groovy', 'kotlin', 'toml' }

M.keys = {
  { 'xp', 'play' },
  { 'xP', 'play_debug' },
  { 'xx', 'run', ft = ANY },
  { 'xd', 'debug', ft = ANY },
  { 'xl', 'last', ft = ANY },
  { 'xs', 'stop', ft = ANY },
  { 'xr', 'restart', ft = ANY },
  { 'xe', 'edit', ft = ANY },
  { 'xn', 'new' },
  { 'xD', 'delete' },
  { 'xa', 'apps', ft = ANY },
  { 'xo', 'log', ft = ANY },
  { 'xi', 'import' },
  { 'xg', 'group', ft = ANY },
  { 'xG', 'group_stop', ft = ANY },
  { 'xE', 'group_edit', ft = ANY },
}

M.server = {
  filetypes = { 'java' },
  code_lens = function(ctx)
    return require('java-tools.tools.run.play.lens').code_lens(ctx)
  end,
  commands = {
    ['java-tools.run.play'] = function(args)
      require('java-tools.tools.run.play.lens').command(false)(args)
    end,
    ['java-tools.run.debug'] = function(args)
      require('java-tools.tools.run.play.lens').command(true)(args)
    end,
  },
}

return M
