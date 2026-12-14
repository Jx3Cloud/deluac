---@mod java-tools.tools.jvm.lint_on_run stale flags when an app starts
---
---@brief [[
---Checks the VM options of a run configuration against its JDK when the run tool starts it, and
---says so when a flag is stale. A flag the JVM refuses is an error. Others are one warning. It
---never blocks or delays the launch, and tells once per configuration and session.
---`tools.jvm.lint_on_run = false`, or turning the jvm tool off, stops it.
---@brief ]]

local flags = require('java-tools.tools.jvm.flags')
local util = require('java-tools.core.util')

local M = {}

local told = {} ---@type table<string, boolean>

---@param cfg java-tools.run.Config
---@param root string
function M.check(cfg, root)
  local key = root .. '\0' .. cfg.name

  local opts = require('java-tools.config.internal').tool('jvm')

  if opts.enabled == false or opts.lint_on_run == false or told[key] then
    return
  end

  local major = cfg.vm_options and cfg.vm_options ~= '' and require('java-tools.core.jvms').major(root, cfg)
  local findings = major and flags.lint(cfg.vm_options, major) or {}

  if #findings == 0 then
    return
  end

  told[key] = true

  local errors, warnings = {}, {}

  for _, f in ipairs(findings) do
    table.insert(f.level == 'error' and errors or warnings, f.message)
  end

  if #errors > 0 then
    util.error(("%s: %s The app won't start. :Java jvm lint fixes it."):format(cfg.name, table.concat(errors, ' ')))
  end

  if #warnings > 0 then
    util.warn(('%s: %s :Java jvm lint fixes them.'):format(cfg.name, table.concat(warnings, ' ')))
  end
end

---Forgets what was told, for the specs.
function M.reset()
  told = {}
end

return M
