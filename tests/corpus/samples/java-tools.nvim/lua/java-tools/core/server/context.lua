---@mod java-tools.server.context what a provider is asked about
---
---@brief [[
---Builds the context every server request gives its providers: the buffer, its text and
---lines, the cursor and the project root. Tokens, line starts and the scan of the text
---are there too, made on first use and shared, so the first provider that wants them
---pays and the rest reuse them.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.server.Ctx
---@field buf integer
---@field path string
---@field filetype string
---@field tick integer Changedtick of the buffer when the context was made.
---@field text string Whole buffer.
---@field lines string[]
---@field row integer 0-based cursor row, when the request has a position.
---@field col integer 0-based byte column.
---@field line string Text of the cursor line.
---@field before string Text of the cursor line before the cursor.
---@field position? lsp.Position
---@field root string Project root.
---@field tokens java-tools.java.Token[] Tokens of `text`, made when first asked for and shared by every provider.
---@field starts integer[] Offset of each line's first byte in `text`, shared the same way.
---@field scan java-tools.java.File Declarations of `text`, shared the same way.

-- The fields that are made on first use, from the one analysis of the buffer's text.
local SHARED = { tokens = true, starts = true, scan = true }

local shared = {
  __index = function(ctx, key)
    if SHARED[key] then
      return require('java-tools.java.analysis').of(ctx.buf, ctx.text, ctx.tick)[key]
    end
  end,
}

---@param uri string
---@param position? lsp.Position
---@return java-tools.server.Ctx|nil
function M.of(uri, position)
  local buf = vim.uri_to_bufnr(uri)

  if not vim.api.nvim_buf_is_loaded(buf) then
    return nil
  end

  local tick = vim.api.nvim_buf_get_changedtick(buf)
  local lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  local path = vim.api.nvim_buf_get_name(buf)
  local ctx = {
    buf = buf,
    tick = tick,
    path = path,
    filetype = vim.bo[buf].filetype,
    lines = lines,
    text = table.concat(lines, '\n'),
    root = require('java-tools.core.project').root(path),
    position = position,
  }

  setmetatable(ctx, shared)

  if position then
    local row, col = util.to_byte(buf, position, 'utf-16')
    ctx.row = row
    ctx.col = col
    ctx.line = lines[row + 1] or ''
    ctx.before = ctx.line:sub(1, col)
  end

  return ctx --[[@as java-tools.server.Ctx]]
end

return M
