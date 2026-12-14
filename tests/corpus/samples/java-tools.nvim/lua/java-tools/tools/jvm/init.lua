---@mod java-tools.tools.jvm JVM diagnostics
---
---@brief [[
---Flight recordings, class histograms and heap dumps of running JVMs, and VM option presets
---and a flag lint for run configurations. The JVM is the app of the run tool when one is
---running, else a pick among the JVMs `jcmd -l` lists, and `jcmd` and `jfr` come from the
---project's JDK. Files go to `<project>/.java-tools/`, and nothing else in the project changes.
---
---Flight recordings need Java 11 or newer. Java 8 from 8u262 records too, but has no `jfr` tool,
---so the file is kept and not summarised. The summary has `jfr view hot-methods` and
---`jfr view gc` on Java 21 and newer, and the GC pauses of `jfr print` before.
---
---`tools.jvm.hprof_viewer` is a command that opens heap dumps, like `'mat'` (Eclipse MAT) or
---`{ 'visualvm', '--openfile' }`. Unset, the dump is only named.
---
---It doesn't ask for trust, because it attaches to a JVM you already started and only edits run
---configurations, so it runs no project code and no build.
---
---When the run tool starts a configuration, its VM options are linted against the JDK it starts
---with, and a stale flag is reported once per session without delaying the launch.
---`tools.jvm.lint_on_run = false` turns that off.
---
---Presets and lint work on the VM options of a run configuration, for the Java version it
---starts with. The OOM preset toggles. The GC log preset is skipped when the options have
---`-Xlog` or `-Xloggc`. The lint knows `UseConcMarkSweepGC` (removed in 14), the old GC log
---flags (deprecated in 9), `MaxPermSize` and `PermSize` (ignored since 8) and `ZGenerational`
---(obsolete in 24), and offers to replace or remove them.
---
---Actions, keys under the prefix:
---  `:Java jvm record`         Jr  start a recording
---  `:Java jvm record_dump`    Jd  save it to .java-tools/jfr
---  `:Java jvm record_stop`    Js  save it and end it
---  `:Java jvm recordings`     Jo  open a recording as a summary
---  `:Java jvm histogram`      Jh  the top 50 classes by memory
---  `:Java jvm heap_dump`      Jm  dump the heap to .java-tools/dumps, after a question
---  `:Java jvm dumps`          Jv  open a heap dump with the viewer
---  `:Java jvm oom [name]`     Jp  toggle the out of memory options of a run configuration
---  `:Java jvm gc_log [name]`  Jg  add GC logging to a run configuration
---  `:Java jvm lint [name]`    Jl  check its VM options for stale flags
---@brief ]]

local function act(module, fn)
  return function(args)
    require('java-tools.tools.jvm.' .. module)[fn](args)
  end
end

local function complete_configs()
  local ok, list = pcall(function()
    return require('java-tools.tools.run.actions').names()
  end)

  return ok and list or {}
end

local M = {
  desc = 'Flight recordings, heap dumps and VM flag checks for running apps',
}

M.actions = {
  record = { desc = 'Start a flight recording on a running JVM', impl = act('recording', 'start') },
  record_dump = {
    desc = 'Save the flight recording to .java-tools/jfr',
    impl = function()
      require('java-tools.tools.jvm.recording').save(false)
    end,
  },
  record_stop = {
    desc = 'Save the flight recording and end it',
    impl = function()
      require('java-tools.tools.jvm.recording').save(true)
    end,
  },
  recordings = {
    desc = 'Open a flight recording as a summary',
    impl = function(args)
      require('java-tools.tools.jvm.recording').open(args[1])
    end,
  },
  histogram = { desc = 'Top 50 classes by memory of a running JVM', impl = act('dumps', 'histogram') },
  heap_dump = { desc = 'Dump the heap of a running JVM', impl = act('dumps', 'heap_dump') },
  dumps = {
    desc = 'Open a heap dump with the viewer',
    impl = function(args)
      require('java-tools.tools.jvm.dumps').open(args[1])
    end,
  },
  oom = {
    desc = 'Toggle the out of memory options of a run configuration',
    impl = act('vm', 'oom'),
    complete = complete_configs,
  },
  gc_log = {
    desc = 'Add GC logging to a run configuration',
    impl = act('vm', 'gc_log'),
    complete = complete_configs,
  },
  lint = {
    desc = 'Check the VM options of a run configuration for stale flags',
    impl = act('vm', 'lint'),
    complete = complete_configs,
  },
}

-- Attaching to a JVM and editing run configurations work from any project file.
local ANY = { 'java', 'jproperties', 'yaml', 'xml', 'html', 'sql', 'groovy', 'kotlin', 'toml' }

M.keys = {
  { 'Jr', 'record', ft = ANY },
  { 'Jd', 'record_dump', ft = ANY },
  { 'Js', 'record_stop', ft = ANY },
  { 'Jo', 'recordings', ft = ANY },
  { 'Jh', 'histogram', ft = ANY },
  { 'Jm', 'heap_dump', ft = ANY },
  { 'Jv', 'dumps', ft = ANY },
  { 'Jp', 'oom', ft = ANY },
  { 'Jg', 'gc_log', ft = ANY },
  { 'Jl', 'lint', ft = ANY },
}

return M
