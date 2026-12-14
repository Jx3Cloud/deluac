---@mod java-tools.tools.spring.actuator.panel live app panel
---
---@brief [[
---A live view of a running Spring Boot app through Actuator. Views:
---
---  1  metrics   heap, non-heap, threads, GC, CPU, uptime, HTTP requests (refreshes every 2s)
---  2  health
---  3  env       property sources and values
---  4  beans
---  5  mappings  every request mapping
---  6  loggers   with `<CR>` to change a level live
---
---  r  refresh    /  filter (env, beans, mappings, loggers)   q  close   ?  help
---
---Metrics refresh only while the panel is on screen.
---@brief ]]

local client = require('java-tools.tools.spring.actuator.client')
local panel = require('java-tools.tools.spring.actuator.panel.state')
local util = require('java-tools.core.util')
local views = require('java-tools.tools.spring.actuator.panel.views')

local VIEWS = panel.VIEWS
local draw = panel.draw
local state = panel.state
local win = panel.win

local M = {}

M.state = state

function M.refresh()
  if win() and state.port then
    views.RENDER[state.view]()
  end
end

local function stop_timer()
  if state.timer then
    state.timer:stop()
  end
end

local function start_timer()
  state.timer = state.timer or vim.uv.new_timer()
  state.timer:stop()
  state.timer:start(
    0,
    2000,
    vim.schedule_wrap(function()
      if not win() then
        stop_timer()
      elseif state.view == 'metrics' then
        M.refresh()
      end
    end)
  )
end

---@param view string
local function show(view)
  state.view = view
  state.filter = nil
  state.last_error = nil
  draw { 'Loading…' }

  if view == 'metrics' then
    start_timer()
  else
    stop_timer()
    M.refresh()
  end
end

---Asks for a level and sets the logger under the cursor.
local function set_level()
  local name = state.rows[vim.api.nvim_win_get_cursor(0)[1] - (state.last_error and 3 or 2)]

  if state.view ~= 'loggers' or not name then
    return
  end

  local levels = vim.list_extend({ 'reset' }, state.levels or { 'TRACE', 'DEBUG', 'INFO', 'WARN', 'ERROR', 'OFF' })

  vim.ui.select(levels, { prompt = 'Level of ' .. name }, function(level)
    if not level then
      return
    end

    M.set_level(state.port, name, level, function()
      M.refresh()
    end)
  end)
end

---Sets a logger's level on a running app.
---@param port integer
---@param name string
---@param level string `reset` clears it.
---@param cb? fun()
function M.set_level(port, name, level, cb)
  local data = { configuredLevel = level ~= 'reset' and level or vim.NIL }

  client.post(port, '/loggers/' .. name, data, function(err)
    if err then
      util.error('Could not set the level: ' .. err)
    else
      util.notify(('%s is now %s'):format(name, level))
    end

    if cb then
      cb()
    end
  end)
end

local HELP = {
  '1-6  switch view: metrics health env beans mappings loggers',
  'r    refresh',
  '/    filter',
  '<CR> change the level of a logger (loggers view)',
  'q    close',
}

local function setup()
  local buf = vim.api.nvim_create_buf(false, true)
  vim.bo[buf].bufhidden = 'hide'
  vim.bo[buf].filetype = 'javaactuator'
  pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://actuator')

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
  end

  for i, v in ipairs(VIEWS) do
    map(tostring(i), function()
      show(v)
    end, v)
  end

  map('r', M.refresh, 'Refresh')
  map('/', function()
    require('java-tools.core.ui').prompt({ prompt = 'Filter: ', default = state.filter or '' }, function(input)
      state.filter = input ~= '' and input or nil
      M.refresh()
    end)
  end, 'Filter')
  map('<CR>', set_level, 'Change level')
  map('<2-LeftMouse>', set_level, 'Change level')
  map('q', '<cmd>close<cr>', 'Close')
  map('?', function()
    vim.notify(table.concat(HELP, '\n'), vim.log.levels.INFO, { title = 'Actuator' })
  end, 'Help')

  vim.api.nvim_create_autocmd({ 'BufWinLeave', 'BufWipeout' }, { buffer = buf, callback = stop_timer })
  vim.api.nvim_create_autocmd('BufWinEnter', {
    buffer = buf,
    callback = function()
      if state.view == 'metrics' then
        start_timer()
      end
    end,
  })

  return buf
end

---Opens the panel for an app.
---@param port? integer|string
---@param view? string
function M.open(port, view)
  client.with_port(port, function(p)
    if state.port ~= p then
      state.history = {}
    end

    state.port = p

    if not state.buf or not vim.api.nvim_buf_is_valid(state.buf) then
      state.buf = setup()
    end

    if not win() then
      vim.cmd('botright vsplit')
      vim.api.nvim_win_set_buf(0, state.buf)
      vim.api.nvim_win_set_width(0, math.max(70, math.floor(vim.o.columns * 0.45)))
      vim.wo.number = false
      vim.wo.relativenumber = false
      vim.wo.wrap = false
      vim.wo.signcolumn = 'no'
    end

    show(view or state.view)
  end)
end

function M.close()
  local w = win()

  if w then
    vim.api.nvim_win_close(w, true)
  end

  stop_timer()
end

return M
