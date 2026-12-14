---@mod java-tools.util.buffers buffers, windows and positions
---
---@brief [[
---Reads buffer text, finds and opens windows, scratch buffers, and converts between
---LSP positions and Neovim rows and byte columns.
---@brief ]]

local M = {}

---@param buf integer
---@return string
function M.buf_text(buf)
  return table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), '\n')
end

---Windows that show `buf`, in every tab.
---@param buf integer
---@return integer[]
function M.wins_of(buf)
  local wins = {}

  for _, win in ipairs(vim.api.nvim_list_wins()) do
    if vim.api.nvim_win_get_buf(win) == buf then
      table.insert(wins, win)
    end
  end

  return wins
end

---Opens `path` and puts the cursor on a 0-based row and byte column.
---@param path string
---@param row? integer
---@param col? integer
function M.jump(path, row, col)
  if vim.api.nvim_buf_get_name(0) ~= path then
    vim.cmd.edit(vim.fn.fnameescape(path))
  end

  if row then
    local count = vim.api.nvim_buf_line_count(0)
    pcall(vim.api.nvim_win_set_cursor, 0, { math.min(row + 1, count), col or 0 })
    vim.cmd('normal! zvzz')
  end
end

---Turns an LSP position into a 0-based row and byte column.
---@param buf integer
---@param pos lsp.Position
---@param encoding? string
---@return integer row, integer col
function M.to_byte(buf, pos, encoding)
  local line = vim.api.nvim_buf_get_lines(buf, pos.line, pos.line + 1, false)[1] or ''
  local ok, col = pcall(vim.str_byteindex, line, encoding or 'utf-16', pos.character, false)

  if not ok then
    col = math.min(pos.character, #line)
  end

  return pos.line, math.min(col, #line)
end

---Turns a 0-based row and byte column of a text line into an LSP position.
---@param line string
---@param row integer
---@param col integer
---@param encoding? string
---@return lsp.Position
function M.to_lsp(line, row, col, encoding)
  col = math.min(col, #line)
  local ok, character = pcall(vim.str_utfindex, line, encoding or 'utf-16', col, false)

  return { line = row, character = ok and character or col }
end

---Opens a scratch buffer in a split.
---@param name string
---@param lines string[]
---@param opts? { filetype?: string, split?: string, modifiable?: boolean }
---@return integer buf
function M.scratch(name, lines, opts)
  opts = opts or {}
  vim.cmd(opts.split or 'botright new')

  local buf = vim.api.nvim_get_current_buf()
  vim.bo[buf].buftype = 'nofile'
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].swapfile = false

  local existing = vim.fn.bufnr(name)

  if existing ~= -1 and existing ~= buf then
    pcall(vim.api.nvim_buf_delete, existing, { force = true })
  end

  pcall(vim.api.nvim_buf_set_name, buf, name)
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
  vim.bo[buf].modifiable = opts.modifiable or false

  if opts.filetype then
    vim.bo[buf].filetype = opts.filetype
  end

  vim.keymap.set('n', 'q', '<cmd>close<cr>', { buffer = buf, nowait = true, desc = 'Close' })

  return buf
end

return M
