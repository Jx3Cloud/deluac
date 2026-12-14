---@mod java-tools.tools.test tests
---
---@brief [[
---Runs JUnit 4, 5, 6 and TestNG tests without nvim-dap. jdtls finds the tests
---(vscode-java-test bundle) and builds the launch arguments, java-tools starts the
---JVM itself and reads the results from the test runner's socket.
---
---Results show as signs and virtual text on the test methods, failures become
---diagnostics, and `:Java test results` opens a panel:
---
---  <CR>  jump to the test       o  output of the test
---  r     rerun it               d  debug it (needs nvim-dap)
---  c     expected vs actual     R  rerun failed
---  q     close
---
---`:Java test compare` opens expected and actual of a failed assertion as a diff.
---
---`]t` and `[t` jump to the next and previous failed test of the buffer. `:Java test source` opens the
---code the last failure ran into, the innermost frame of its stack trace in your main sources.
---
---Set `tools.test.runner = 'build'` to run through `mvn test -Dtest=...` or
---`gradle test --tests ...` instead.
---@brief ]]

local function run(scope)
  return function()
    require('java-tools.tools.test.runner').run(scope)
  end
end

local M = {
  desc = 'Run, debug and navigate tests',
}

function M.bundles()
  return require('java-tools.core.install').java_extensions('java_test')
end

M.actions = {
  nearest = { desc = 'Run the test under the cursor', impl = run('nearest') },
  class = { desc = 'Run the tests of this class', impl = run('class') },
  file = { desc = 'Run every test in this file', impl = run('file') },
  package = { desc = 'Run the tests of this package', impl = run('package') },
  all = { desc = 'Run every test of the project', impl = run('all') },
  last = {
    desc = 'Run the last test run again',
    impl = function()
      require('java-tools.tools.test.runner').run_last()
    end,
  },
  failed = {
    desc = 'Rerun the tests that failed',
    impl = function()
      require('java-tools.tools.test.runner').run_failed()
    end,
  },
  debug = {
    desc = 'Debug the test under the cursor',
    impl = function()
      require('java-tools.tools.test.runner').run('nearest', { debug = true })
    end,
  },
  ['debug-class'] = {
    desc = 'Debug the tests of this class',
    impl = function()
      require('java-tools.tools.test.runner').run('class', { debug = true })
    end,
  },
  coverage = {
    desc = 'Run the tests of this class with coverage',
    impl = function()
      require('java-tools.tools.test.runner').run('class', { coverage = true })
    end,
  },
  ['coverage-report'] = {
    desc = 'Coverage per file in the quickfix list, least covered first',
    impl = function()
      require('java-tools.tools.test.coverage').report()
    end,
  },
  ['coverage-clear'] = {
    desc = 'Hide coverage signs',
    impl = function()
      require('java-tools.tools.test.coverage').clear()
    end,
  },
  compare = {
    desc = 'Expected and actual of the failed test, side by side',
    impl = function()
      require('java-tools.tools.test.runner').compare()
    end,
  },
  results = {
    desc = 'Show the results panel',
    impl = function()
      require('java-tools.tools.test.panel').toggle()
    end,
  },
  output = {
    desc = 'Output of the test under the cursor',
    impl = function()
      require('java-tools.tools.test.runner').show_output()
    end,
  },
  stop = {
    desc = 'Stop the running tests',
    impl = function()
      require('java-tools.tools.test.runner').stop()
    end,
  },
  clear = {
    desc = 'Clear test results from the buffers',
    impl = function()
      require('java-tools.tools.test.results').clear()
    end,
  },
  ['next-failed'] = {
    desc = 'Next failed test in this file',
    impl = function()
      require('java-tools.tools.test.failures').jump(1)
    end,
  },
  ['prev-failed'] = {
    desc = 'Previous failed test in this file',
    impl = function()
      require('java-tools.tools.test.failures').jump(-1)
    end,
  },
  source = {
    desc = 'Jump to the project code the last failure ran into',
    impl = function()
      require('java-tools.tools.test.failures').jump_to_source()
    end,
  },
  ['goto'] = {
    desc = 'Jump between a class and its test, offering to create the test',
    impl = function()
      require('java-tools.tools.test.navigate').toggle()
    end,
  },
}

M.keys = {
  { 'tt', 'nearest' },
  { 'tc', 'class' },
  { 'tf', 'file' },
  { 'tp', 'package' },
  { 'ta', 'all' },
  { 'tl', 'last' },
  { 'tF', 'failed' },
  { 'td', 'debug' },
  { 'tD', 'debug-class' },
  { 'tv', 'coverage' },
  { 'tV', 'coverage-clear' },
  { 'tC', 'coverage-report' },
  { 'te', 'compare' },
  { 'tr', 'results' },
  { 'to', 'output' },
  { 'ts', 'stop' },
  { 'tx', 'clear' },
  { 'tg', 'goto' },
  { 'tj', 'source' },
  { ']t', 'next-failed', absolute = true },
  { '[t', 'prev-failed', absolute = true },
}

function M.health()
  local h = vim.health

  if #M.bundles() > 0 then
    h.ok('vscode-java-test bundle installed')
  else
    h.error('vscode-java-test is not installed', { 'Run :Java install java_test' })
  end
end

return M
