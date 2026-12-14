---@mod java-tools.lens.click clicking a lens
---
---@brief [[
---A `<LeftMouse>` mapping on Java buffers. A click on the title of a lens in the text at the
---end of a line runs that lens's command: Run, Debug, a references count, a Send request. The
---text starts after the line's own text and the padding, so a click is placed by the display
---width of the line. Every other click, the spaces between titles included, does what it
---always did.
---@brief ]]

local draw = require('java-tools.core.lens.draw')
local lens = require('java-tools.core.lens')

local M = {}

---The lens a mouse position is on, or nil when it is on anything else.
---@param pos table `getmousepos()`
---@return java-tools.lens.Item|nil
function M.hit(pos)
  if pos.winid == 0 or pos.line == 0 then
    return nil
  end

  local buf = vim.api.nvim_win_get_buf(pos.winid)
  local items = lens.items(buf, pos.line - 1)

  if #items == 0 then
    return nil
  end

  local info = vim.fn.getwininfo(pos.winid)[1]
  local text = vim.api.nvim_buf_get_lines(buf, pos.line - 1, pos.line, false)[1] or ''
  local first = vim.fn.screenpos(pos.winid, pos.line, 1).row
  local width = info.width - info.textoff
  local leftcol = vim.api.nvim_win_call(pos.winid, function()
    return vim.fn.winsaveview().leftcol
  end)

  -- The cell of the click, counted along the line as if it did not wrap.
  local cell = (pos.screenrow - first) * width + pos.wincol - 1 - info.textoff + leftcol
  local start = vim.fn.strdisplaywidth(text)

  for _, segment in ipairs(draw.layout(items)) do
    if cell >= start + segment.from and cell < start + segment.to then
      return segment.item
    end
  end
end

---The mapping: runs the lens that was clicked, and clicks as usual either way.
---@return string
function M.click()
  local hit = M.hit(vim.fn.getmousepos())

  if hit then
    local buf = vim.api.nvim_get_current_buf()
    local client = vim.lsp.get_client_by_id(hit.client_id)

    if client then
      vim.schedule(function()
        client:exec_cmd(hit.lens.command, { bufnr = buf })
      end)
    end
  end

  return '<LeftMouse>'
end

---Sets the click on a buffer.
---@param buf integer
function M.map(buf)
  vim.keymap.set('n', '<LeftMouse>', M.click, { buffer = buf, expr = true, desc = 'Java: click a code lens' })
end

return M
