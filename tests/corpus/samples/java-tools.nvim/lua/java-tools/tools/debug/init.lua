---@mod java-tools.tools.debug debugging
---
---@brief [[
---Debugs Java with nvim-dap and the vscode-java-debug adapter running inside jdtls.
---
---It registers the `java` adapter and fills in the main class, classpath, module
---path and java executable of each launch, so a launch config needs no more than
---`{ type = 'java', request = 'launch', name = 'App' }`. Main classes of the
---project show up as configurations on their own.
---
---Actions, keys under the prefix:
---  `:Java debug start`       d d  debug a main class
---  `:Java debug attach`      d a  attach to a JVM started with -agentlib:jdwp (port 5005)
---  `:Java debug hotswap`     d h  push changed classes into the running JVM
---  `:Java debug breakpoint`  d b  toggle a breakpoint on the line
---  `:Java debug condition`   d B  breakpoint that stops when an expression is true
---  `:Java debug logpoint`    d l  breakpoint that logs a message and does not stop
---  `:Java debug continue`    d c  run on to the next breakpoint
---  `:Java debug step_over`   d n  next line
---  `:Java debug step_into`   d i  into the call
---  `:Java debug step_out`    d o  out to the caller
---  `:Java debug run_to_cursor` d r  run to the line under the cursor
---  `:Java debug evaluate`    d e  value of the word under the cursor or the selection
---  `:Java debug ui`          d u  show or hide the values (nvim-dap-ui, else the scopes)
---  `:Java debug terminate`   d x  end the session
---
---Debug a main from the code with the Debug code lens or `:Java run play_debug`, see
---`java-tools.tools.run`.
---
---Saved files are hot swapped into a running debug session by default. Set
---`tools.debug.hotswap = false` to turn it off.
---
---Without nvim-dap everything else works, and the Debug lens says nvim-dap is needed. When
---the program starts under the debugger, nvim-dap-ui opens if it is installed, else the
---scopes open in a sidebar of nvim-dap's widgets, and both close when the session ends.
---nvim-dap-virtual-text shows values beside the code when it is installed.
---@brief ]]

local M = {
  desc = 'Debug with nvim-dap',
}

function M.bundles()
  return require('java-tools.core.install').java_extensions('java_debug')
end

function M.settings(java)
  java.debug = vim.tbl_deep_extend('keep', java.debug or {}, {
    settings = {
      hotCodeReplace = 'auto',
      enableRunDebugCodeLens = false,
      showStaticVariables = false,
      showQualifiedNames = false,
      maxStringLength = 0,
      numericFormat = 'decimal',
      showLogicalStructure = true,
      showToString = true,
    },
  })
end

M.actions = {
  start = {
    desc = 'Debug a main class',
    impl = function()
      require('java-tools.tools.debug.dap').start()
    end,
  },
  attach = {
    desc = 'Attach to a running JVM',
    impl = function(args)
      require('java-tools.tools.debug.dap').attach(args[1], args[2])
    end,
  },
  hotswap = {
    desc = 'Hot swap changed classes into the debugged JVM',
    impl = function()
      require('java-tools.tools.debug.dap').hotswap()
    end,
  },
}

local function session()
  return require('java-tools.tools.debug.session')
end

local function stepper(name, desc)
  return {
    desc = desc,
    impl = function()
      session()[name]()
    end,
  }
end

M.actions.breakpoint = stepper('toggle_breakpoint', 'Toggle a breakpoint')
M.actions.condition = stepper('conditional_breakpoint', 'Breakpoint with a condition')
M.actions.logpoint = stepper('logpoint', 'Breakpoint that logs a message')
M.actions.continue = stepper('continue', 'Continue to the next breakpoint')
M.actions.step_over = stepper('step_over', 'Step over')
M.actions.step_into = stepper('step_into', 'Step into')
M.actions.step_out = stepper('step_out', 'Step out')
M.actions.run_to_cursor = stepper('run_to_cursor', 'Run to the cursor')
M.actions.ui = stepper('toggle_ui', 'Show or hide the debug values')
M.actions.terminate = stepper('terminate', 'End the debug session')

M.actions.evaluate = {
  desc = 'Evaluate the expression under the cursor or selected',
  impl = function(_, opts)
    session().evaluate(opts)
  end,
}

M.keys = {
  { 'dd', 'start' },
  { 'da', 'attach' },
  { 'dh', 'hotswap' },
  { 'db', 'breakpoint' },
  { 'dB', 'condition' },
  { 'dl', 'logpoint' },
  { 'dc', 'continue' },
  { 'dn', 'step_over' },
  { 'di', 'step_into' },
  { 'do', 'step_out' },
  { 'dr', 'run_to_cursor' },
  { 'de', 'evaluate', mode = { 'n', 'x' } },
  { 'du', 'ui' },
  { 'dx', 'terminate' },
}

function M.setup()
  if package.loaded.dap or pcall(require, 'dap') then
    require('java-tools.tools.debug.dap').register()
  end
end

function M.on_attach()
  -- nvim-dap may load after java-tools; register once it is there.
  if not M.registered and pcall(require, 'dap') then
    M.registered = true
    require('java-tools.tools.debug.dap').register()
  end
end

function M.health()
  local h = vim.health

  if pcall(require, 'dap') then
    h.ok('nvim-dap found')
  else
    h.warn('nvim-dap not found. Debugging needs it.', { 'Install mfussenegger/nvim-dap' })
  end

  if #M.bundles() > 0 then
    h.ok('vscode-java-debug bundle installed')
  else
    h.error('vscode-java-debug is not installed', { 'Run :Java install java_debug' })
  end
end

return M
