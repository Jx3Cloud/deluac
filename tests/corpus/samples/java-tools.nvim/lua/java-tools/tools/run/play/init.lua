---@mod java-tools.tools.run.play run and debug from the code
---
---@brief [[
---Starts the main of a Java file at once, with no picker: from the Run and Debug code lenses,
---from a click, or from the keys. A run configuration the user already has for that main
---runs, else one is made and saved. The output opens in a terminal split at the bottom, the
---cursor stays in the code, and the next run of the same app takes that split over.
---@brief ]]

local async = require('java-tools.core.async')
local configs = require('java-tools.tools.run.configs')
local jdtls = require('java-tools.core.jdtls')
local mains = require('java-tools.tools.run.play.mains')
local util = require('java-tools.core.util')

local M = {}

---The configuration that runs a target: a Java file outside a build, or a compact file, runs
---as a source file. A main in a build uses the configuration saved for its class, else a
---new one.
---@param t java-tools.run.Target
---@return java-tools.run.Config cfg, boolean new
function M.config(t)
  local root = t.root

  if t.compact or require('java-tools.core.project').get(root).build == 'none' then
    return require('java-tools.tools.run.source').for_file(root, t.path), false
  end

  for _, c in ipairs(configs.load(root).configs) do
    if c.main == t.class and c.type ~= 'source' and c.type ~= 'junit' then
      return c, false
    end
  end

  local cfg = {
    name = t.name,
    type = t.kind == 'boot' and 'spring-boot' or 'application',
    main = t.class,
    build_before = true,
  }
  local n = 1

  while configs.get(root, cfg.name) do
    n = n + 1
    cfg.name = t.name .. ' ' .. n
  end

  return cfg, true
end

---Why a configuration cannot start yet, or nil. Everything that goes through jdtls waits for it
---to have imported the project. A Spring Boot app falls back to the build tool without it.
---@param cfg java-tools.run.Config
---@param t java-tools.run.Target
---@param debug boolean
---@return string|nil
function M.blocked(cfg, t, debug)
  local needs = debug or (cfg.type ~= 'source' and cfg.type ~= 'spring-boot' and cfg.runner ~= 'build')

  if not needs then
    return nil
  end

  local client = require('java-tools.tools.run.process').client_of(t.root) or (cfg.type == 'source' and jdtls.client())
  local name = vim.fs.basename(t.root)

  if not client then
    return ('jdtls is not running for %s. Open a file of it and wait for the Java status to say ready.'):format(name)
  elseif require('java-tools.core.jdtls.handlers').status[client.root_dir] ~= 'ready' then
    return ('jdtls is still importing %s. Try again when the Java status says ready.'):format(name)
  end
end

---Runs or debugs a target at once.
---@param t java-tools.run.Target
---@param opts? { debug?: boolean }
function M.start(t, opts)
  local debug = opts and opts.debug or false

  if debug and not require('java-tools.tools.debug.session').dap() then
    return
  end

  async.run(function()
    local cfg, new = M.config(t)
    local why = M.blocked(cfg, t, debug)

    if why then
      util.warn(why)
      return
    end

    if new then
      configs.put(t.root, cfg)
    end

    require('java-tools.tools.run.process').start(cfg, t.root, { debug = debug })
  end)
end

---Runs or debugs the main under the cursor, or the first one of the file when the cursor is
---above them all.
---@param opts? { debug?: boolean }
function M.here(opts)
  local buf = vim.api.nvim_get_current_buf()
  local ctx = require('java-tools.core.server').ctx(vim.uri_from_bufnr(buf))
  local found = ctx and mains.of(ctx) or {}
  local main = ctx and mains.at(found, vim.api.nvim_win_get_cursor(0)[1] - 1)

  if not main then
    local file = vim.fs.basename(vim.api.nvim_buf_get_name(buf))

    if ctx and #found > 0 then
      util.warn(mains.blocked_reason(ctx.root))
    else
      util.warn(('%s has no main method to run. Add `public static void main(String[] args)`.'):format(file))
    end

    return
  end

  M.start(mains.target(ctx, main), opts)
end

return M
