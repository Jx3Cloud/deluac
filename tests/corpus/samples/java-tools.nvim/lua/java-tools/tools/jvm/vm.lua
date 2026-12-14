---@mod java-tools.tools.jvm.vm VM options of run configurations
---
---@brief [[
---The OOM and GC log presets and the stale flag lint, applied to the `vm_options` of a run
---configuration of the run tool. The Java version is the one the configuration starts with.
---@brief ]]

local async = require('java-tools.core.async')
local configs = require('java-tools.tools.run.configs')
local flags = require('java-tools.tools.jvm.flags')
local jvms = require('java-tools.core.jvms')
local presets = require('java-tools.tools.jvm.presets')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---Picks a run configuration, by name when given. Must run inside |java-tools.async| `run`.
---@param name? string
---@return java-tools.run.Config|nil cfg
---@return string|nil root
local function pick(name)
  local root = require('java-tools.tools.run.actions.pick').root()
  local list = configs.load(root).configs
  local cfg = name and configs.get(root, name)
    or ui.pick_one(list, 'Run configuration', function(c)
      return c.name
    end, true)

  if not cfg then
    util.notify(#list == 0 and 'No run configurations yet. :Java run new makes one.' or 'No such run configuration')
  end

  return cfg, root
end

---@param root string
---@param cfg java-tools.run.Config
---@param vm_options string
local function save(root, cfg, vm_options)
  cfg.vm_options = vm_options ~= '' and vm_options or nil
  configs.put(root, cfg)
end

---@param args string[]
function M.oom(args)
  async.run(function()
    local cfg, root = pick(args[1])

    if not cfg or not root then
      return
    end

    local words, what = presets.toggle(configs.words(cfg.vm_options), presets.oom(root))
    save(root, cfg, flags.join(words))

    if what == 'added' then
      util.notify(
        ('%s now dumps the heap to %s when memory runs out, then exits.'):format(cfg.name, presets.dumps_dir(root))
      )
    else
      util.notify(('Took the out of memory options off %s.'):format(cfg.name))
    end
  end)
end

---@param args string[]
function M.gc_log(args)
  async.run(function()
    local cfg, root = pick(args[1])

    if not cfg or not root then
      return
    end

    local words = configs.words(cfg.vm_options)

    if presets.has_gc_log(words) then
      util.notify(('%s already logs GC with -Xlog or -Xloggc, so it stays as it is.'):format(cfg.name))
      return
    end

    vim.list_extend(words, presets.gc(root, jvms.major(root, cfg) or 21))
    save(root, cfg, flags.join(words))
    util.notify(('%s now logs GC to %s.'):format(cfg.name, presets.gc_log(root)))
  end)
end

---@param args string[]
function M.lint(args)
  async.run(function()
    local cfg, root = pick(args[1])

    if not cfg or not root then
      return
    end

    local major = jvms.major(root, cfg) or 21
    local findings = flags.lint(cfg.vm_options, major)

    if #findings == 0 then
      util.notify(('The VM options of %s look fine on Java %d.'):format(cfg.name, major))
      return
    end

    local lines, can_replace = {}, false

    for _, f in ipairs(findings) do
      table.insert(lines, f.replace and ('%s Use %s.'):format(f.message, f.replace) or f.message)
      can_replace = can_replace or f.replace ~= nil
    end

    util.notify(cfg.name .. ':\n' .. table.concat(lines, '\n'), vim.log.levels.WARN)

    local choices = can_replace and { 'Replace', 'Remove', 'Leave' } or { 'Remove', 'Leave' }
    local choice = async.select(choices, { prompt = 'Fix the VM options' })

    if choice == 'Replace' or choice == 'Remove' then
      save(root, cfg, flags.fix(cfg.vm_options, findings, choice == 'Remove'))
      util.notify(('Fixed the VM options of %s.'):format(cfg.name))
    end
  end)
end

return M
