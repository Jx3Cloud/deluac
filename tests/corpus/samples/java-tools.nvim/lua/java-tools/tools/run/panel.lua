---@mod java-tools.tools.run.panel running apps panel
---
---@brief [[
---Every app started this session with its status,
---pid, port and uptime.
---
---  <CR>  show its log        s  stop
---  r     restart             d  restart in the debugger
---  S     stop all            R  restart all that run
---  m     metrics (actuator)  o  open http://localhost:<port>
---  x     forget exited apps  q  close
---@brief ]]

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.run.panel')
---@type integer|nil
M.buf = nil
---@type table<integer, java-tools.run.App>
local rows = {}
local timer ---@type uv.uv_timer_t|nil

local HL = { running = 'DiagnosticOk', starting = 'DiagnosticInfo', exited = 'Comment', failed = 'DiagnosticError' }

local function win()
  if not M.buf or not vim.api.nvim_buf_is_valid(M.buf) then
    return nil
  end

  for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    if vim.api.nvim_win_get_buf(w) == M.buf then
      return w
    end
  end
end

---@param secs integer
---@return string
local function uptime(secs)
  if secs < 60 then
    return secs .. 's'
  elseif secs < 3600 then
    return ('%dm%02ds'):format(secs / 60, secs % 60)
  end

  return ('%dh%02dm'):format(secs / 3600, secs % 3600 / 60)
end

function M.render()
  if not win() then
    return
  end

  local process = require('java-tools.tools.run.process')
  local lines = { ('%-28s %-9s %-8s %-6s %s'):format('APP', 'STATUS', 'PID', 'PORT', 'UP') }
  rows = {}

  for _, app in ipairs(process.list()) do
    table.insert(
      lines,
      ('%-28s %-9s %-8s %-6s %s'):format(
        ((app.group and (app.group .. '/') or '') .. app.name):sub(1, 28),
        app.status,
        app.pid or '',
        app.port or '',
        (app.status == 'running' or app.status == 'starting') and uptime(os.time() - app.started) or ''
      )
    )
    rows[#lines] = app
  end

  if #lines == 1 then
    table.insert(lines, 'Nothing running. Start one with :Java run run.')
  end

  vim.bo[M.buf].modifiable = true
  vim.api.nvim_buf_set_lines(M.buf, 0, -1, false, lines)
  vim.bo[M.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(M.buf, ns, 0, -1)
  vim.api.nvim_buf_set_extmark(M.buf, ns, 0, 0, { end_col = #lines[1], hl_group = 'Title' })

  for row, app in pairs(rows) do
    vim.api.nvim_buf_set_extmark(M.buf, ns, row - 1, 29, { end_col = 38, hl_group = HL[app.status] or 'Normal' })
  end
end

local function current()
  return rows[vim.api.nvim_win_get_cursor(0)[1]]
end

local HELP = {
  '<CR>  show the log',
  's     stop',
  'r     restart',
  'd     restart in the debugger',
  'S     stop all',
  'R     restart all that run',
  'm     JVM metrics (actuator)',
  'o     open http://localhost:<port>',
  'x     forget exited apps',
  'q     close',
}

local function restart(debug)
  local app = current()

  if not app then
    return
  end

  require('java-tools.core.async').run(function()
    require('java-tools.tools.run.process').start(app.cfg, app.root, { debug = debug })
  end)
end

local function setup()
  local buf = vim.api.nvim_create_buf(false, true)
  vim.bo[buf].bufhidden = 'hide'
  vim.bo[buf].filetype = 'javaapps'
  pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://apps')

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
  end

  local process = function()
    return require('java-tools.tools.run.process')
  end

  local show = function()
    local app = current()

    if app then
      process().show(app)
    end
  end

  map('<CR>', show, 'Log')
  map('<2-LeftMouse>', show, 'Log')
  map('s', function()
    local app = current()

    if app then
      process().stop(app)
    end
  end, 'Stop')
  map('r', function()
    restart(false)
  end, 'Restart')
  map('d', function()
    restart(true)
  end, 'Debug')
  map('S', function()
    process().stop_all()
  end, 'Stop all')
  map('R', function()
    local running = vim.tbl_filter(function(a)
      return a.status == 'running' or a.status == 'starting'
    end, process().list())

    require('java-tools.core.async').run(function()
      for _, app in ipairs(running) do
        local again = process().start(app.cfg, app.root, { quiet = true })

        if again then
          again.group = app.group
        end
      end
    end)
  end, 'Restart all')
  map('m', function()
    local app = current()

    if app then
      require('java-tools.tools.spring.actuator.panel').open(app.port)
    end
  end, 'Metrics')
  map('o', function()
    local app = current()

    if app and app.port then
      vim.ui.open('http://localhost:' .. app.port)
    end
  end, 'Open in browser')
  map('x', function()
    process().prune()
    M.render()
  end, 'Forget exited')
  map('q', '<cmd>close<cr>', 'Close')
  map('?', function()
    vim.notify(table.concat(HELP, '\n'), vim.log.levels.INFO, { title = 'Apps' })
  end, 'Help')

  vim.api.nvim_create_autocmd({ 'BufWinLeave', 'BufWipeout' }, {
    buffer = buf,
    callback = function()
      if timer then
        timer:stop()
      end
    end,
  })

  return buf
end

function M.open()
  if not M.buf or not vim.api.nvim_buf_is_valid(M.buf) then
    M.buf = setup()
  end

  if not win() then
    vim.cmd('botright 10split')
    vim.api.nvim_win_set_buf(0, M.buf)
    vim.wo.number = false
    vim.wo.relativenumber = false
    vim.wo.signcolumn = 'no'
  end

  -- Uptime ticks only while the panel is on screen.
  timer = timer or vim.uv.new_timer()
  timer:stop()
  timer:start(
    1000,
    1000,
    vim.schedule_wrap(function()
      if win() then
        M.render()
      elseif timer then
        timer:stop()
      end
    end)
  )

  M.render()
end

function M.toggle()
  local w = win()

  if w then
    vim.api.nvim_win_close(w, true)
  else
    M.open()
  end
end

return M
