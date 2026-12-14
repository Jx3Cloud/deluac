---@mod java-tools.tools.run.source.command commands that run a source file
---
---@brief [[
---The argument lists for a source file: `java File.java` through the source launcher, or
---javac into a cache folder and `java -cp` on the result. Compiled classes never go next
---to the sources.
---@brief ]]

local configs = require('java-tools.tools.run.configs')

local M = {}

---@class java-tools.run.source.Plan
---@field features java-tools.run.source.Features
---@field keys string[] The features the file uses.
---@field jdk java-tools.Jdk
---@field preview boolean Needs `--enable-preview`.
---@field launch boolean Runs through the source launcher, else javac first.

---@class java-tools.run.source.Command
---@field compile? string[] javac, run first.
---@field out? string Folder of the compiled classes.
---@field run string[]
---@field class string The class that starts.
---@field vm string[] JVM options: the preview flag and the config's.
---@field args string[] Program arguments.

---Where the classes of a file compile to.
---@param file string
---@return string
function M.out_dir(file)
  return vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'run', vim.fn.sha256(file):sub(1, 12))
end

---The commands of a plan. A debug build always compiles with `-g`, so the debugger sees
---local variables, and never goes through the source launcher.
---@param plan java-tools.run.source.Plan
---@param cfg java-tools.run.Config
---@param debug? boolean
---@return java-tools.run.source.Command
function M.build(plan, cfg, debug)
  local f, major = plan.features, plan.jdk.major
  local run = { plan.jdk.java }
  local flags = plan.preview and { '--enable-preview' } or {}
  local vm = vim.list_extend(vim.deepcopy(flags), configs.words(cfg.vm_options))
  local args = configs.words(cfg.args)

  if plan.launch and not debug then
    vim.list_extend(run, flags)
    vim.list_extend(run, plan.preview and { '--source', tostring(major) } or {})
    vim.list_extend(run, configs.words(cfg.vm_options))
    table.insert(run, f.file)
    vim.list_extend(run, args)

    return { run = run, class = f.class, vm = vm, args = args }
  end

  local out = M.out_dir(f.file)
  -- No annotation processors: on Java 21 and older javac would load any it finds in the folder.
  local compile = { vim.fs.joinpath(plan.jdk.path, 'bin', 'javac'), '-proc:none' }

  vim.list_extend(compile, flags)
  vim.list_extend(compile, debug and { '-g' } or {})
  vim.list_extend(compile, plan.preview and { '--release', tostring(major) } or {})
  vim.list_extend(compile, { '-d', out, f.file })
  vim.list_extend(compile, f.siblings)

  vim.list_extend(run, vm)
  vim.list_extend(run, { '-cp', out, f.class })
  vim.list_extend(run, args)

  return { compile = compile, out = out, run = run, class = f.class, vm = vm, args = args }
end

return M
