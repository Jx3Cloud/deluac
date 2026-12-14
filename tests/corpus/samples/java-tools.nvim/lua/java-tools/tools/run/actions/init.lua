---@mod java-tools.tools.run.actions run actions
---
---@brief [[
---The `:Java run ...` actions.
---@brief ]]

local async = require('java-tools.core.async')
local configs = require('java-tools.tools.run.configs')
local groups = require('java-tools.tools.run.actions.groups')
local pick_mod = require('java-tools.tools.run.actions.pick')
local util = require('java-tools.core.util')

local M = {
  group_names = groups.group_names,
  group = groups.group,
  group_stop = groups.group_stop,
  group_edit = groups.group_edit,
}

local root, mains, from_main, pick = pick_mod.root, pick_mod.mains, pick_mod.from_main, pick_mod.pick

---@return string[]
function M.names()
  return vim.tbl_map(function(c)
    return c.name
  end, configs.load(root()).configs)
end

function M.run(args)
  async.run(function()
    local r = root()
    local cfg = (not args[1] and require('java-tools.tools.run.source').current(r)) or pick('Run', args[1])

    if cfg then
      require('java-tools.tools.run.process').start(cfg, r)
    end
  end)
end

function M.play()
  require('java-tools.tools.run.play').here()
end

function M.play_debug()
  require('java-tools.tools.run.play').here { debug = true }
end

function M.debug(args)
  async.run(function()
    local cfg = pick('Debug', args[1])

    if cfg then
      require('java-tools.tools.run.process').start(cfg, root(), { debug = true })
    end
  end)
end

function M.last()
  local r = root()
  local data = configs.load(r)
  local cfg = data.last and configs.get(r, data.last)

  if not cfg then
    M.run {}
    return
  end

  async.run(function()
    require('java-tools.tools.run.process').start(cfg, r)
  end)
end

function M.stop()
  local process = require('java-tools.tools.run.process')
  local running = vim.tbl_filter(function(a)
    return a.status == 'running' or a.status == 'starting'
  end, process.list())

  if #running == 0 then
    local session = require('java-tools.tools.debug.session')

    if session.active() then
      session.terminate()
    else
      util.notify('Nothing is running')
    end

    return
  end

  async.run(function()
    local items = vim.list_extend({ { name = 'All', all = true } }, running)

    if #running == 1 then
      items = running
    end

    local app = require('java-tools.core.ui').pick_one(items, 'Stop', function(a)
      return a.all and 'All apps' or ('%s (pid %s)'):format(a.name, a.pid or '?')
    end, true)

    if app and app.all then
      process.stop_all()
    elseif app then
      process.stop(app)
    end
  end)
end

function M.restart()
  local process = require('java-tools.tools.run.process')
  local apps = process.list()
  local app = apps[#apps]

  if not app then
    M.last()
    return
  end

  async.run(function()
    process.start(app.cfg, app.root)
  end)
end

---Opens a config in an editable buffer. `:w` saves it.
---@param cfg java-tools.run.Config
---@param r string
local function edit(cfg, r)
  local old = cfg.name
  local buf = vim.api.nvim_create_buf(false, true)
  vim.bo[buf].buftype = 'acwrite'
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].filetype = 'yaml'
  pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://run-config/' .. cfg.name)
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, configs.to_lines(cfg))
  vim.bo[buf].modified = false

  vim.api.nvim_create_autocmd('BufWriteCmd', {
    buffer = buf,
    callback = function()
      local new = configs.from_lines(vim.api.nvim_buf_get_lines(buf, 0, -1, false))

      if not new.name or new.name == '' then
        util.error('A run configuration needs a name')
        return
      end

      new.type = new.type or 'application'
      configs.put(r, new, old)
      old = new.name
      vim.bo[buf].modified = false
      util.notify('Saved run configuration ' .. new.name)
    end,
  })

  vim.cmd('botright split')
  vim.api.nvim_win_set_buf(0, buf)
  vim.api.nvim_win_set_height(0, math.min(32, #configs.to_lines(cfg) + 2))
  vim.keymap.set('n', 'q', '<cmd>close<cr>', { buffer = buf, nowait = true })
  vim.fn.search('^main:', 'w')
end

function M.edit(args)
  async.run(function()
    local cfg = pick('Edit', args[1])

    if cfg then
      vim.schedule(function()
        edit(cfg, root())
      end)
    end
  end)
end

function M.new()
  async.run(function()
    local r = root()
    local list = mains()
    local m = require('java-tools.core.ui').pick_one(list, 'Main class', function(x)
      return x.mainClass
    end)

    local cfg = m and from_main(m, r) or { name = 'New configuration', type = 'application', build_before = true }
    local base = cfg.name
    local n = 1

    while configs.get(r, cfg.name) do
      n = n + 1
      cfg.name = base .. ' ' .. n
    end

    configs.put(r, cfg)
    vim.schedule(function()
      edit(cfg, r)
    end)
  end)
end

function M.delete(args)
  async.run(function()
    local cfg = pick('Delete', args[1])

    if cfg and require('java-tools.core.ui').confirm('Delete ' .. cfg.name .. '?') then
      configs.remove(root(), cfg.name)
      util.notify('Deleted ' .. cfg.name)
    end
  end)
end

function M.import()
  local n = configs.import(root())
  util.notify(
    n > 0 and ('Imported %d run configuration(s) from .idea'):format(n) or 'No new run configurations in .idea'
  )
end

function M.apps()
  require('java-tools.tools.run.panel').toggle()
end

function M.log()
  local process = require('java-tools.tools.run.process')
  local apps = process.list()

  if #apps == 0 then
    util.notify('No app has run yet')
    return
  end

  process.show(apps[#apps])
end

return M
