---@mod java-tools.lens.draw what a line of lenses looks like
---
---@brief [[
---Groups the lenses of every client by line, orders them (Run and Debug first, then by column)
---and lays their titles out as one end-of-line text: padding, then the titles with two spaces
---between them. The click uses the same layout to tell which title a cell belongs to.
---@brief ]]

local play = require('java-tools.tools.run.play.lens')

local M = {}

M.PAD = '  '
M.SEP = '  '
M.MAX = 48

---@class java-tools.lens.Item
---@field title string
---@field lens lsp.CodeLens
---@field client_id integer
---@field order integer Where it came in, which breaks ties.

---@class java-tools.lens.Segment
---@field item java-tools.lens.Item
---@field from integer First cell of the title, counted from the end of the line text.
---@field to integer One past its last cell.

local FIRST = { [play.RUN] = 1, [play.DEBUG] = 2 }

---A title on one line, trimmed and cut at `MAX` cells.
---@param title string
---@return string
function M.title(title)
  title = vim.trim((title:gsub('%s+', ' ')))

  if vim.fn.strdisplaywidth(title) > M.MAX then
    title = vim.fn.strcharpart(title, 0, M.MAX - 1) .. '…'
  end

  return title
end

---@param a java-tools.lens.Item
---@param b java-tools.lens.Item
---@return boolean
local function before(a, b)
  local ra, rb = FIRST[a.lens.command.command] or 3, FIRST[b.lens.command.command] or 3

  if ra ~= rb then
    return ra < rb
  end

  local ca, cb = a.lens.range.start.character, b.lens.range.start.character

  if ca ~= cb then
    return ca < cb
  end

  return a.order < b.order
end

---The lenses with a command, by 0-based line, each line in display order.
---@param found table<integer, lsp.CodeLens[]> Lenses by client id.
---@return table<integer, java-tools.lens.Item[]>
function M.rows(found)
  local rows, order = {}, 0

  local ids = vim.tbl_keys(found)
  table.sort(ids)

  for _, client_id in ipairs(ids) do
    for _, lens in ipairs(found[client_id]) do
      local title = lens.command and lens.command.title and M.title(lens.command.title)

      if title and title ~= '' then
        local row = lens.range.start.line
        order = order + 1
        rows[row] = rows[row] or {}
        table.insert(rows[row], { title = title, lens = lens, client_id = client_id, order = order })
      end
    end
  end

  for _, items in pairs(rows) do
    table.sort(items, before)
  end

  return rows
end

---Where each title of a line sits.
---@param items java-tools.lens.Item[]
---@return java-tools.lens.Segment[]
function M.layout(items)
  local segments = {}
  local at = vim.fn.strdisplaywidth(M.PAD)

  for _, item in ipairs(items) do
    local width = vim.fn.strdisplaywidth(item.title)
    table.insert(segments, { item = item, from = at, to = at + width })
    at = at + width + vim.fn.strdisplaywidth(M.SEP)
  end

  return segments
end

---The virtual text of a line.
---@param items java-tools.lens.Item[]
---@return { [1]: string, [2]: string }[]
function M.chunks(items)
  local hl = require('java-tools.core.decor').HL
  local text = {}

  for _, item in ipairs(items) do
    table.insert(text, item.title)
  end

  return { { M.PAD .. table.concat(text, M.SEP), hl } }
end

return M
