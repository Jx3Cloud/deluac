---@mod java-tools.tools.maven.pom.edit line edits of a pom.xml
---
---@brief [[
---Turns text positions into rows, finds the indentation a file uses, replaces the text of
---one element and applies an edit to a list of lines.
---@brief ]]

local M = {}

---@class java-tools.pom.Edit
---@field row integer 0-based first line replaced.
---@field del integer Number of lines replaced (0 inserts).
---@field lines string[] New lines.

---0-based row of a 1-based byte offset.
---@param text string
---@param offset integer
---@return integer row, integer col 0-based column
function M.pos(text, offset)
  local row = 0
  local line_start = 1

  for nl in text:sub(1, offset - 1):gmatch('()\n') do
    row = row + 1
    line_start = nl + 1
  end

  return row, offset - line_start
end

---Indentation of the line holding `offset`.
---@param text string
---@param offset integer
---@return string
function M.indent_at(text, offset)
  local row = M.pos(text, offset)
  local line = vim.split(text, '\n', { plain = true })[row + 1] or ''

  return line:match('^%s*')
end

---The indent step the file uses: a tab, or the smallest run of spaces between nesting levels.
---@param text string
---@return string
function M.indent_unit(text)
  if text:find('\n\t<') then
    return '\t'
  end

  local smallest

  for spaces in text:gmatch('\n( +)<') do
    if not smallest or #spaces < smallest then
      smallest = #spaces
    end
  end

  return string.rep(' ', smallest or 4)
end

---Replaces the text of a leaf node. Keeps the rest of the line.
---@param text string
---@param node java-tools.pom.Node
---@param value string
---@return java-tools.pom.Edit|nil
function M.set_text(text, node, value)
  if not node.text_s then
    -- Empty element: put the value right after the open tag.
    if not node.close_s then
      return nil
    end

    node = vim.tbl_extend('force', node, { text_s = node.open_e + 1, text_e = node.open_e })
  end

  local row, col = M.pos(text, node.text_s)
  local erow, ecol = M.pos(text, node.text_e)
  local lines = vim.split(text, '\n', { plain = true })

  if row ~= erow then
    return nil
  end

  local line = lines[row + 1]

  return { row = row, del = 1, lines = { line:sub(1, col) .. value .. line:sub(ecol + 2) } }
end

---Applies an edit to a list of lines and returns the new list.
---@param lines string[]
---@param edit java-tools.pom.Edit
---@return string[]
function M.apply(lines, edit)
  local out = {}

  for i = 1, edit.row do
    out[#out + 1] = lines[i]
  end

  for _, l in ipairs(edit.lines) do
    out[#out + 1] = l
  end

  for i = edit.row + edit.del + 1, #lines do
    out[#out + 1] = lines[i]
  end

  return out
end

return M
