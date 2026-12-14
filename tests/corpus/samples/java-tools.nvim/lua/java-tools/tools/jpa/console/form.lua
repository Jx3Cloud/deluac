---@mod java-tools.tools.jpa.console.form the parameters form
---
---@brief [[
---One floating form for every parameter of a query, a line each: `title (String) = value`.
---Edit the values, `<CR>` runs, `q` or `<Esc>` in normal mode cancels. A blank value is
---missing, so the form stays open and says which. Type `null` for NULL.
---@brief ]]

local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---@param p java-tools.jpa.Param
---@return string
local function prefix(p)
  return p.type and ('%s (%s) = '):format(p.label, p.type) or (p.label .. ' = ')
end

---Values typed in the lines of the form, by parameter key.
---@param list java-tools.jpa.Param[]
---@param lines string[]
---@return table<string, string>
function M.read(list, lines)
  local values = {}

  for i, p in ipairs(list) do
    values[p.key] = (lines[i] or ''):match('^[^=]*=%s?(.*)$') or ''
  end

  return values
end

---Opens the form. Calls back with the typed values, or nil when cancelled.
---@param opts { title: string, params: java-tools.jpa.Param[], values: table<string, string> }
---@param validate fun(values: table<string, string>): string|nil Why the values can't run, if so.
---@param cb fun(values: table<string, string>|nil)
function M.open(opts, validate, cb)
  local lines, width = {}, ui.min_width()

  for i, p in ipairs(opts.params) do
    lines[i] = prefix(p) .. (opts.values[p.key] or '')
    width = math.max(width, vim.fn.strdisplaywidth(lines[i]) + 4)
  end

  local buf = vim.api.nvim_create_buf(false, true)
  vim.bo[buf].bufhidden = 'wipe'
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)

  local win = vim.api.nvim_open_win(buf, true, {
    relative = 'editor',
    style = 'minimal',
    border = 'rounded',
    width = math.min(width, vim.o.columns - 8),
    height = #lines,
    row = math.floor(vim.o.lines * 0.3),
    col = math.floor((vim.o.columns - math.min(width, vim.o.columns - 8)) / 2),
    title = ' ' .. opts.title .. ' ',
    title_pos = 'center',
    footer = ' <CR> run  q cancel ',
    footer_pos = 'center',
  })

  local done = false

  local function finish(values)
    if done then
      return
    end

    done = true
    vim.cmd.stopinsert()
    pcall(vim.api.nvim_win_close, win, true)
    vim.schedule(function()
      cb(values)
    end)
  end

  local function submit()
    local values = M.read(opts.params, vim.api.nvim_buf_get_lines(buf, 0, -1, false))
    local problem = validate(values)

    if problem then
      return util.warn(problem)
    end

    finish(values)
  end

  for _, mode in ipairs { 'i', 'n' } do
    vim.keymap.set(mode, '<CR>', submit, { buffer = buf, nowait = true, desc = 'Run the query' })
  end

  for _, lhs in ipairs { 'q', '<Esc>' } do
    vim.keymap.set('n', lhs, function()
      finish(nil)
    end, { buffer = buf, nowait = true, desc = 'Cancel' })
  end

  -- Typing starts at the end of the first value.
  vim.cmd.startinsert { bang = true }

  vim.api.nvim_create_autocmd('WinLeave', {
    buffer = buf,
    once = true,
    callback = function()
      finish(nil)
    end,
  })
end

return M
