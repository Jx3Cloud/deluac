---@mod java-tools.tools.test.panel test results panel
---
---@brief [[
---A buffer with the results of the last run, grouped by class:
---
---  <CR>  jump to the test       o  its output and stack trace
---  r     rerun it               d  debug it
---  R     rerun failed           a  rerun all of the last run
---  f     show only failures     ?  help
---  q     close
---@brief ]]

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.test.panel')
local NAME = 'java-tools://test-results'

---@type integer|nil
M.buf = nil
local only_failed = false
---@type table<integer, java-tools.test.Result|{ class: string }>
local line_items = {}

local ICON = { passed = '✓', failed = '✗', skipped = '○', running = '…' }
local HL =
  { passed = 'DiagnosticOk', failed = 'DiagnosticError', skipped = 'DiagnosticWarn', running = 'DiagnosticInfo' }

local function win()
  if not M.buf then
    return nil
  end

  for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    if vim.api.nvim_win_get_buf(w) == M.buf then
      return w
    end
  end
end

---Redraws the panel when it is visible.
function M.render()
  if not M.buf or not vim.api.nvim_buf_is_valid(M.buf) or not win() then
    return
  end

  local runner = require('java-tools.tools.test.runner')
  local run = runner.last
  local lines, hls = {}, {}
  line_items = {}

  if not run or not run.parser then
    lines = { 'No test run yet. Run one with :Java test nearest.' }
  else
    local tests = run.parser:tests()
    local by_class, order = {}, {}

    for _, r in ipairs(tests) do
      if not only_failed or r.status == 'failed' then
        if not by_class[r.class] then
          by_class[r.class] = {}
          table.insert(order, r.class)
        end

        table.insert(by_class[r.class], r)
      end
    end

    local s = run.summary
    local head = s and ('%d passed  %d failed  %d skipped'):format(s.passed, s.failed, s.skipped)
      or ('running… %d done'):format(#tests)
    table.insert(lines, head .. (only_failed and '   (failures only)' or ''))
    table.insert(lines, '')

    for _, class in ipairs(order) do
      local failed = vim.iter(by_class[class]):any(function(r)
        return r.status == 'failed'
      end)
      local status = failed and 'failed' or 'passed'
      table.insert(lines, ICON[status] .. ' ' .. class)
      table.insert(hls, { #lines - 1, 0, #ICON[status], HL[status] })
      line_items[#lines] = { class = class }

      for _, r in ipairs(by_class[class]) do
        local dur = r.duration and ('  %dms'):format(math.floor(r.duration)) or ''
        local text = ('    %s %s%s'):format(ICON[r.status] or '?', r.display or r.method, dur)
        table.insert(lines, text)
        table.insert(hls, { #lines - 1, 4, 4 + #(ICON[r.status] or '?'), HL[r.status] or 'Normal' })
        line_items[#lines] = r

        if r.status == 'failed' and r.message then
          table.insert(lines, '        ' .. r.message:gsub('\n.*', ''):sub(1, 160))
          table.insert(hls, { #lines - 1, 8, -1, 'DiagnosticVirtualTextError' })
          line_items[#lines] = r
        end
      end
    end
  end

  vim.bo[M.buf].modifiable = true
  vim.api.nvim_buf_set_lines(M.buf, 0, -1, false, lines)
  vim.bo[M.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(M.buf, ns, 0, -1)

  for _, h in ipairs(hls) do
    pcall(vim.api.nvim_buf_set_extmark, M.buf, ns, h[1], h[2], {
      end_col = h[3] >= 0 and h[3] or nil,
      end_row = h[3] < 0 and h[1] + 1 or nil,
      hl_group = h[4],
    })
  end
end

local function current()
  return line_items[vim.api.nvim_win_get_cursor(0)[1]]
end

local function jump()
  local item = current()

  if not item then
    return
  end

  local results = require('java-tools.tools.test.results')
  local loc = item.method and results.locations[results.key(item.class, item.method)] or results.locations[item.class]

  if not loc then
    return
  end

  vim.cmd('wincmd p')
  local path = vim.uri_to_fname(loc.uri)
  require('java-tools.core.util').jump(path, loc.range.start.line, loc.range.start.character)
end

local HELP = {
  '<CR>  jump to the test',
  'o     output and stack trace',
  'r     rerun it',
  'd     debug it',
  'c     expected vs actual, as a diff',
  'R     rerun failed',
  'a     rerun the last run',
  'f     toggle failures only',
  'q     close',
}

local function setup_buf()
  local buf = vim.api.nvim_create_buf(false, true)
  vim.bo[buf].bufhidden = 'hide'
  vim.bo[buf].filetype = 'javatestresults'
  pcall(vim.api.nvim_buf_set_name, buf, NAME)

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
  end

  local runner = function()
    return require('java-tools.tools.test.runner')
  end

  map('<CR>', jump, 'Jump to the test')
  map('<2-LeftMouse>', jump, 'Jump to the test')
  map('o', function()
    local item = current()
    local util = require('java-tools.core.util')
    util.scratch('java-tools://test-output', runner().output_of(item and item.method and item or nil), {
      filetype = 'javastacktrace',
    })
  end, 'Output')
  map('r', function()
    local item = current()

    if item and item.method then
      runner().run_result(item --[[@as java-tools.test.Result]])
    end
  end, 'Rerun')
  map('d', function()
    local item = current()

    if item and item.method then
      runner().run_result(item --[[@as java-tools.test.Result]], { debug = true })
    end
  end, 'Debug')
  map('c', function()
    local item = current()

    if item and item.status == 'failed' then
      require('java-tools.tools.test.compare').open(item --[[@as java-tools.test.Result]])
    end
  end, 'Expected vs actual')
  map('R', function()
    runner().run_failed()
  end, 'Rerun failed')
  map('a', function()
    runner().run_last()
  end, 'Rerun the last run')
  map('f', function()
    only_failed = not only_failed
    M.render()
  end, 'Failures only')
  map('q', '<cmd>close<cr>', 'Close')
  map('?', function()
    vim.notify(table.concat(HELP, '\n'), vim.log.levels.INFO, { title = 'Test results' })
  end, 'Help')

  return buf
end

function M.open()
  if not M.buf or not vim.api.nvim_buf_is_valid(M.buf) then
    M.buf = setup_buf()
  end

  if not win() then
    vim.cmd('botright vsplit')
    vim.api.nvim_win_set_buf(0, M.buf)
    vim.api.nvim_win_set_width(0, math.max(50, math.floor(vim.o.columns * 0.35)))
    vim.wo.number = false
    vim.wo.relativenumber = false
    vim.wo.signcolumn = 'no'
    vim.wo.wrap = false
  end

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
