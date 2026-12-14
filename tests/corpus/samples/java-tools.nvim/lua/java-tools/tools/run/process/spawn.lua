---@mod java-tools.tools.run.process.spawn the terminal of an app
---
---@brief [[
---Starts an app in a hidden terminal buffer, reads its startup log for the port and the
---moment it is up, and shows its log in a split.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Port patterns of the usual servers.
local PORT_PATTERNS = {
  'Tomcat started on port[s]?%(?s?%)?:?%s*(%d+)',
  'Tomcat started on port (%d+)',
  'Netty started on port (%d+)',
  'Jetty started on port[s]?%s*(%d+)',
  'Undertow started on port[s]?%s*(%d+)',
  'started on port[s]?%(?s?%)?:?%s*(%d+)',
  'Listening on .-:(%d+)',
}

---@param line string
---@return integer|nil
function M.port_in(line)
  for _, p in ipairs(PORT_PATTERNS) do
    local port = line:match(p)

    if port then
      return tonumber(port)
    end
  end
end

-- How long an app must keep running after Spring says it started before it counts as up.
-- An app without a server logs "Started" and exits right after.
M.UP_AFTER_MS = 1000

---@param app java-tools.run.App
local function on_line(app, line)
  if app.plain then
    return
  end

  if not app.port then
    local port = M.port_in(line)

    if port then
      app.port = port
      app.status = 'running'
      require('java-tools.tools.run.panel').render()
    end
  end

  -- The port line often comes first and already marks the app running, so the notice
  -- keys on Spring's own "Started" line.
  if not app.spring_started and app.status ~= 'failed' and line:find('Started %S+ in [%d.]+ seconds') then
    app.status = 'running'
    app.spring_started = true
    require('java-tools.tools.run.panel').render()

    if not app.quiet then
      vim.defer_fn(function()
        if app.status == 'running' then
          util.notify(app.name .. ' is up' .. (app.port and (' on port ' .. app.port) or ''))
        end
      end, M.UP_AFTER_MS)
    end
  end
end

---Keys of a log buffer: ]a and [a go to the next and previous app's log.
---@param app java-tools.run.App
local function log_keys(app)
  vim.keymap.set('n', ']a', function()
    require('java-tools.tools.run.process').cycle(app, 1)
  end, { buffer = app.buf, desc = 'Log of the next app' })

  vim.keymap.set('n', '[a', function()
    require('java-tools.tools.run.process').cycle(app, -1)
  end, { buffer = app.buf, desc = 'Log of the previous app' })
end

---Starts an app in a hidden terminal buffer.
---@param app java-tools.run.App
---@param env table<string, string>
---@param cwd string
---@param argfile string|nil
function M.spawn(app, env, cwd, argfile)
  local buf = vim.api.nvim_create_buf(false, false)
  vim.bo[buf].bufhidden = 'hide'
  app.buf = buf

  local partial = ''
  local was_normal = vim.fn.mode() == 'n'

  local ok, err = pcall(vim.api.nvim_buf_call, buf, function()
    app.job = vim.fn.jobstart(app.cmd, {
      term = true,
      cwd = cwd,
      -- jobstart rejects an empty env table.
      env = next(env) and env or nil,
      on_stdout = function(_, data)
        if not data then
          return
        end

        data[1] = partial .. data[1]
        partial = data[#data]

        for i = 1, #data - 1 do
          on_line(app, (data[i]:gsub('\27%[[%d;]*m', '')))
        end
      end,
      on_exit = function(_, code)
        app.code = code
        -- A stop ends with SIGTERM (143), the terminal's SIGHUP (129) or Ctrl-C (130); none is a failure.
        local stopped = code == 143 or code == 129 or code == 130
        app.status = (code == 0 or app.stopping or stopped) and 'exited' or 'failed'

        if argfile then
          os.remove(argfile)
        end

        vim.schedule(function()
          require('java-tools.tools.run.panel').render()

          if app.status == 'failed' and not app.stopping then
            util.warn(('%s exited with %d. :Java run log shows why.'):format(app.name, code))
          elseif code == 0 and app.spring_started and not app.stopping and not app.quiet then
            util.notify(app.name .. ' started, ran and exited')
          end
        end)
      end,
    })
  end)

  M.keep_normal(was_normal)

  if not ok then
    app.job = 0
    util.error('Could not start ' .. app.name .. ': ' .. tostring(err))
  end

  if (app.job or 0) <= 0 then
    app.status = 'failed'
    util.error('Could not start ' .. app.name)
    return
  end

  app.pid = vim.fn.jobpid(app.job)
  pcall(vim.api.nvim_buf_set_name, buf, ('java-tools://run/%d/%s'):format(app.id, app.name))
  log_keys(app)
end

---The window that still shows the log of an earlier run of the same app.
---@param app java-tools.run.App
---@return integer|nil
local function window_of_last_run(app)
  local apps = require('java-tools.tools.run.process').apps

  for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    local buf = vim.api.nvim_win_get_buf(win)

    for _, other in pairs(apps) do
      if other ~= app and other.name == app.name and other.buf == buf then
        return win
      end
    end
  end
end

---Undoes insert mode a `TermOpen` autocmd started for a terminal that runs in the
---background. A common `TermOpen term://* startinsert` applies it to the window the user is
---in, so typing a command would land in the code.
---@param was_normal boolean Whether Neovim was in normal mode before the terminal started.
function M.keep_normal(was_normal)
  if not was_normal then
    return
  end

  local function undo()
    if vim.fn.mode() == 'i' and not M.in_terminal() then
      vim.cmd.stopinsert()
    end
  end

  vim.schedule(undo)

  -- The terminal may start a moment later, so insert mode can come after the check above.
  local id = vim.api.nvim_create_autocmd('ModeChanged', {
    pattern = '*:i',
    once = true,
    callback = function()
      vim.schedule(undo)
    end,
  })

  vim.defer_fn(function()
    pcall(vim.api.nvim_del_autocmd, id)
  end, M.KEEP_NORMAL_MS)
end

-- How long after an app's terminal starts that insert mode is taken as the terminal's doing.
M.KEEP_NORMAL_MS = 600

---Whether the user is in a terminal buffer, where insert mode is theirs to keep.
---@return boolean
function M.in_terminal()
  return vim.bo.buftype == 'terminal'
end

---Shows the log terminal of an app in a split at the bottom. A run of an app that has a
---log window open takes that window over, and the cursor stays in the code.
---@param app java-tools.run.App
function M.show(app)
  if not app.buf or not vim.api.nvim_buf_is_valid(app.buf) then
    util.warn('No log for ' .. app.name)
    return
  end

  for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    if vim.api.nvim_win_get_buf(w) == app.buf then
      vim.api.nvim_set_current_win(w)
      return
    end
  end

  local last = window_of_last_run(app)

  if last then
    vim.api.nvim_win_set_buf(last, app.buf)
    vim.api.nvim_win_call(last, function()
      vim.cmd('normal! G')
    end)

    return
  end

  -- Opened without entering it: entering a terminal fires BufEnter, and a common
  -- `BufEnter term://*` startinsert would carry insert mode back into the code.
  local win = vim.api.nvim_open_win(app.buf, false, {
    split = 'below',
    win = -1,
    height = math.max(10, math.floor(vim.o.lines * 0.3)),
  })

  vim.api.nvim_win_call(win, function()
    vim.cmd('normal! G')
  end)
end

return M
