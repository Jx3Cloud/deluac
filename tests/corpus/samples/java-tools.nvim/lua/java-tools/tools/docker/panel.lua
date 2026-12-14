---@mod java-tools.tools.docker.panel containers panel
---
---@brief [[
---The compose containers of a project:
---
---  <CR>  follow its logs     r  restart     s  stop     S  start
---  x     open a shell        R  refresh     q  close
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.docker')
local state = { buf = nil, root = nil, rows = {} }

local function docker()
  return config.tool('docker').cmd or 'docker'
end

local function win()
  if not state.buf or not vim.api.nvim_buf_is_valid(state.buf) then
    return nil
  end

  for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    if vim.api.nvim_win_get_buf(w) == state.buf then
      return w
    end
  end
end

---Parses `docker compose ps --format json`: one object per line, or one array.
---@param out string
---@return table[]
function M.parse(out)
  out = vim.trim(out or '')

  if out == '' then
    return {}
  end

  local ok, data = pcall(vim.json.decode, out)

  if ok and type(data) == 'table' then
    return vim.islist(data) and data or { data }
  end

  local list = {}

  for line in out:gmatch('[^\n]+') do
    local ok2, obj = pcall(vim.json.decode, line)

    if ok2 and type(obj) == 'table' then
      table.insert(list, obj)
    end
  end

  return list
end

local function draw(lines, hls)
  vim.bo[state.buf].modifiable = true
  vim.api.nvim_buf_set_lines(state.buf, 0, -1, false, lines)
  vim.bo[state.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(state.buf, ns, 0, -1)

  for _, h in ipairs(hls or {}) do
    pcall(vim.api.nvim_buf_set_extmark, state.buf, ns, h[1], h[2], { end_col = h[3], hl_group = h[4] })
  end
end

function M.refresh()
  if not win() then
    return
  end

  require('java-tools.core.children').system(
    { docker(), 'compose', 'ps', '--all', '--format', 'json' },
    { cwd = state.root, text = true },
    function(res)
      vim.schedule(function()
        if not win() then
          return
        end

        if res.code ~= 0 then
          draw { 'docker compose ps failed:', vim.trim(res.stderr or '') }
          return
        end

        local list = M.parse(res.stdout)
        local head = ('%-24s %-28s %-10s %s'):format('SERVICE', 'IMAGE', 'STATE', 'PORTS')
        local lines, hls = { head }, { { 0, 0, #head, 'Title' } }
        state.rows = {}

        for _, c in ipairs(list) do
          -- IPv4 and IPv6 publish the same port twice; show it once.
          local seen, published = {}, {}

          for _, p in ipairs(c.Publishers or {}) do
            local text = (p.PublishedPort or 0) > 0 and (p.PublishedPort .. '->' .. p.TargetPort) or nil

            if text and not seen[text] then
              seen[text] = true
              table.insert(published, text)
            end
          end

          local ports = #published > 0 and table.concat(published, ' ') or (c.Ports or '')
          table.insert(
            lines,
            ('%-24s %-28s %-10s %s'):format(c.Service or c.Name, (c.Image or ''):sub(1, 28), c.State or '', ports)
          )
          state.rows[#lines] = c
          table.insert(hls, { #lines - 1, 54, 64, c.State == 'running' and 'DiagnosticOk' or 'Comment' })
        end

        if #lines == 1 then
          table.insert(lines, 'No containers. :Java docker up starts the compose services.')
        end

        draw(lines, hls)
      end)
    end
  )
end

local function current()
  return state.rows[vim.api.nvim_win_get_cursor(0)[1]]
end

---@param verb string
local function compose(verb)
  return function()
    local c = current()

    if not c then
      return
    end

    require('java-tools.core.children').system(
      { docker(), 'compose', verb, c.Service },
      { cwd = state.root, text = true },
      function(res)
        vim.schedule(function()
          if res.code ~= 0 then
            util.error(vim.trim(res.stderr or ''))
          end

          M.refresh()
        end)
      end
    )
  end
end

local HELP = { '<CR> follow logs', 'r restart', 's stop', 'S start', 'x shell', 'R refresh', 'q close' }

local function setup()
  local buf = vim.api.nvim_create_buf(false, true)
  vim.bo[buf].bufhidden = 'hide'
  vim.bo[buf].filetype = 'javadocker'
  pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://containers')

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
  end

  local logs = function()
    local c = current()

    if c then
      require('java-tools.tools.docker.actions').terminal(
        { docker(), 'compose', 'logs', '-f', '--tail', '200', c.Service },
        state.root,
        'logs ' .. c.Service
      )
    end
  end

  map('<CR>', logs, 'Logs')
  map('<2-LeftMouse>', logs, 'Logs')
  map('r', compose('restart'), 'Restart')
  map('s', compose('stop'), 'Stop')
  map('S', compose('start'), 'Start')
  map('x', function()
    local c = current()

    if c then
      require('java-tools.tools.docker.actions').terminal(
        { docker(), 'compose', 'exec', c.Service, 'sh' },
        state.root,
        'shell ' .. c.Service
      )
      vim.cmd('wincmd p')
      vim.cmd('startinsert')
    end
  end, 'Shell')
  map('R', M.refresh, 'Refresh')
  map('q', '<cmd>close<cr>', 'Close')
  map('?', function()
    vim.notify(table.concat(HELP, '\n'), vim.log.levels.INFO, { title = 'Containers' })
  end, 'Help')

  return buf
end

---@param root string
function M.open(root)
  state.root = root

  if not state.buf or not vim.api.nvim_buf_is_valid(state.buf) then
    state.buf = setup()
  end

  if not win() then
    vim.cmd('botright 12split')
    vim.api.nvim_win_set_buf(0, state.buf)
    vim.wo.number = false
    vim.wo.relativenumber = false
    vim.wo.signcolumn = 'no'
  end

  draw { 'Loading…' }
  M.refresh()
end

return M
