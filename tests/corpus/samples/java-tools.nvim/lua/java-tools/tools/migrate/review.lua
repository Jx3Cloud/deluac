---@mod java-tools.tools.migrate.review the diff review window
---
---@brief [[
---Two floating windows: the changed files on the left, the unified diff of the file under
---the cursor on the right. Everything is a key:
---
---  a            accept this file and move on
---  s            skip this file and move on
---  A            accept every file
---  <CR>         apply the accepted files
---  <C-d> <C-u>  scroll the diff
---  q or <Esc>   quit without applying
---
---A file nobody decided on counts as skipped.
---@brief ]]

local M = {}

local KIND = { modified = 'M', added = 'A', deleted = 'D', renamed = 'R' }

---One line of the file list: the decision, the kind of change, the path and the size.
---@param file java-tools.migrate.File
---@param status 'accepted'|'skipped'|nil
---@return string
function M.label(file, status)
  local mark = ({ accepted = '[x]', skipped = '[-]' })[status] or '[ ]'

  return ('%s %s %s  +%d -%d'):format(mark, KIND[file.kind], file.path, file.added, file.removed)
end

---Opens a scratch buffer that lives and dies with its window.
---@param lines string[]
---@param filetype? string
---@return integer buf
local function scratch(lines, filetype)
  local buf = vim.api.nvim_create_buf(false, true)

  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].modifiable = false
  vim.bo[buf].filetype = filetype or ''

  return buf
end

---Shows the review and calls back once.
---@param recipe java-tools.migrate.Recipe
---@param files java-tools.migrate.File[]
---@param on_done fun(accepted: table<string, boolean>|nil) nil when the review was quit
function M.open(recipe, files, on_done)
  local status = {} ---@type table<integer, 'accepted'|'skipped'>
  local width = math.floor(vim.o.columns * 0.92)
  local height = math.floor((vim.o.lines - 4) * 0.85)
  local left = math.min(math.max(36, math.floor(width * 0.3)), width - 20)
  local row = math.floor((vim.o.lines - height) / 2) - 1
  local col = math.floor((vim.o.columns - width) / 2)

  local list = scratch {}
  local preview = scratch({}, 'diff')

  local list_win = vim.api.nvim_open_win(list, true, {
    relative = 'editor',
    row = row,
    col = col,
    width = left,
    height = height,
    border = 'rounded',
    title = (' %s '):format(recipe.title),
    footer = ' a accept  s skip  A all  <CR> apply  q quit ',
    footer_pos = 'center',
  })
  local preview_win = vim.api.nvim_open_win(preview, false, {
    relative = 'editor',
    row = row,
    col = col + left + 2,
    width = width - left - 2,
    height = height,
    border = 'rounded',
    title = ' diff ',
  })

  vim.wo[list_win].cursorline = true
  vim.wo[preview_win].wrap = false

  local function current()
    return vim.api.nvim_win_get_cursor(list_win)[1]
  end

  local function draw()
    local lines = {}

    for i, f in ipairs(files) do
      lines[i] = M.label(f, status[i])
    end

    vim.bo[list].modifiable = true
    vim.api.nvim_buf_set_lines(list, 0, -1, false, lines)
    vim.bo[list].modifiable = false

    local f = files[current()]

    vim.bo[preview].modifiable = true
    vim.api.nvim_buf_set_lines(preview, 0, -1, false, vim.split(f.text, '\n', { trimempty = true }))
    vim.bo[preview].modifiable = false
    vim.api.nvim_win_set_cursor(preview_win, { 1, 0 })
  end

  local function close()
    for _, win in ipairs { list_win, preview_win } do
      if vim.api.nvim_win_is_valid(win) then
        vim.api.nvim_win_close(win, true)
      end
    end
  end

  local function decide(value)
    return function()
      local i = current()

      status[i] = value
      draw()
      vim.api.nvim_win_set_cursor(list_win, { math.min(i + 1, #files), 0 })
    end
  end

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = list, nowait = true, desc = desc })
  end

  local function scroll(key)
    return function()
      vim.api.nvim_win_call(preview_win, function()
        vim.cmd.normal { vim.keycode(key), bang = true }
      end)
    end
  end

  map('a', decide('accepted'), 'Accept this file')
  map('s', decide('skipped'), 'Skip this file')
  map('A', function()
    for i in ipairs(files) do
      status[i] = 'accepted'
    end

    draw()
  end, 'Accept every file')
  map('<C-d>', scroll('<C-d>'), 'Scroll the diff down')
  map('<C-u>', scroll('<C-u>'), 'Scroll the diff up')
  map('q', function()
    close()
    on_done(nil)
  end, 'Quit')
  map('<Esc>', function()
    close()
    on_done(nil)
  end, 'Quit')
  map('<CR>', function()
    local accepted = {}

    for i, f in ipairs(files) do
      accepted[f.path] = status[i] == 'accepted' or nil
    end

    close()
    on_done(accepted)
  end, 'Apply the accepted files')

  vim.api.nvim_create_autocmd('CursorMoved', { buffer = list, callback = draw })
  vim.api.nvim_create_autocmd('WinClosed', {
    buffer = list,
    once = true,
    callback = function()
      vim.schedule(close)
    end,
  })

  draw()
end

return M
