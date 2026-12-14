---@mod java-tools.tools.database.console.history Console history
---
---@brief [[
---Remembers the statements a console ran and picks an earlier one back into the buffer.
---@brief ]]

local util = require('java-tools.core.util')
local store = require('java-tools.tools.database.console.store')

local M = {}

local function config()
  return require('java-tools.config.internal').tool('database')
end

---@param root string
---@param src java-tools.db.Source
---@param text string
function M.history_add(root, src, text)
  util.write_file(
    store.history_file(root),
    vim.json.encode { t = os.time(), id = src.id, sql = text } .. '\n',
    { private = true, append = true }
  )
end

---Picks an earlier statement of this console's datasource and puts it at the cursor.
---@param buf integer
function M.history(buf)
  local db = vim.b[buf].java_tools_db

  if not db then
    util.warn('Open a console first')
    return
  end

  local items = {}
  local seen = {}
  local lines = vim.fn.readfile(store.history_file(db.root), '', -(config().history or 1000))

  for i = #lines, 1, -1 do
    local e = util.json(lines[i])

    if e and e.id == db.id and not seen[e.sql] then
      seen[e.sql] = true
      table.insert(items, e)
    end
  end

  vim.ui.select(items, {
    prompt = 'History',
    format_item = function(e)
      return os.date('%m-%d %H:%M  ', e.t) .. e.sql:gsub('%s+', ' ')
    end,
  }, function(e)
    if not e then
      return
    end

    local row = vim.api.nvim_win_get_cursor(0)[1]
    local new = vim.split(e.sql .. ';', '\n', { plain = true })
    table.insert(new, 1, '')
    vim.api.nvim_buf_set_lines(buf, row, row, false, new)
    vim.api.nvim_win_set_cursor(0, { row + 2, 0 })
  end)
end

return M
