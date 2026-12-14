---@mod java-tools.tools.designer.form.apply writing source changes
---
---@brief [[
---Puts a transformed file back through its buffer, as the smallest set of line edits,
---so undo, marks and jdtls all follow along. A buffer that had no unsaved changes is
---saved right after, so the index and the compiler see the change.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---The buffer of a file, loaded.
---@param path string
---@return integer
local function load(path)
  local buf = vim.fn.bufadd(path)
  vim.fn.bufload(buf)

  return buf
end

---Replaces the text of a file with `new`.
---@param path string
---@param new string
function M.apply(path, new)
  local buf = load(path)
  local was_modified = vim.bo[buf].modified
  local old_lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  local new_lines = vim.split(new, '\n', { plain = true })
  local diff = (vim.text and vim.text.diff) or vim.diff

  local hunks = diff(table.concat(old_lines, '\n') .. '\n', table.concat(new_lines, '\n') .. '\n', {
    result_type = 'indices',
  }) --[[@as integer[][] ]]

  -- Bottom first, so earlier hunks keep their line numbers.
  for i = #hunks, 1, -1 do
    local start_old, count_old, start_new, count_new = unpack(hunks[i])
    local replacement = vim.list_slice(new_lines, start_new, start_new + count_new - 1)

    if count_old == 0 then
      vim.api.nvim_buf_set_lines(buf, start_old, start_old, false, replacement)
    else
      vim.api.nvim_buf_set_lines(buf, start_old - 1, start_old - 1 + count_old, false, replacement)
    end
  end

  if not was_modified then
    vim.api.nvim_buf_call(buf, function()
      vim.cmd('silent keepalt keepjumps write')
    end)
  end

  require('java-tools.java.index').update(vim.fs.normalize(path))
end

---Runs a text transform on a file and writes the result back.
---
---The text always comes from the file's buffer, so a trailing newline on disk does not
---turn into an extra blank line.
---@param path string
---@param fn fun(text: string): string|nil, string|nil
---@return boolean ok
function M.edit(path, fn)
  local buf = load(path)
  local text = table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), '\n')
  local new, err = fn(text)

  if not new then
    util.error(err or ('Could not change ' .. path))
    return false
  end

  M.apply(path, new)

  return true
end

---Text of a file as the designer edits it: its buffer's lines.
---@param path string
---@return string
function M.text(path)
  local buf = load(path)

  return table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), '\n')
end

return M
