---@mod java-tools.tools.database.results.keys keys of the results grid
---
---@brief [[
---Paging, cell views, yanking, editing and cancelling in a results buffer.
---@brief ]]

local edit = require('java-tools.tools.database.results.edit')
local grid = require('java-tools.tools.database.grid')
local jdbc = require('java-tools.tools.database.jdbc')
local results = require('java-tools.tools.database.results')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

local function yank(text, what)
  vim.fn.setreg('"', text)
  pcall(vim.fn.setreg, '+', text)
  util.notify('Yanked ' .. what)
end

---@param st java-tools.db.Results
local function show_cell(st)
  local r, c = results.cell_at_cursor(st)

  if not r then
    return
  end

  local v = results.value(st, r, c)
  local text = (v == vim.NIL or v == nil) and 'NULL' or tostring(v)

  -- JSON values read better pretty-printed.
  if text:match('^%s*[{%[]') then
    local ok, decoded = pcall(vim.json.decode, text)

    if ok then
      local pok, pretty = pcall(vim.json.encode, decoded, { indent = '  ' })
      text = pok and pretty or text
    end
  end

  local lines = vim.split(text, '\n', { plain = true })
  local col = st.columns[c]
  vim.lsp.util.open_floating_preview(lines, text:match('^%s*[{%[]') and 'json' or 'text', {
    border = 'rounded',
    title = (' %s %s '):format(col.name, col.type or ''),
    max_width = math.floor(vim.o.columns * 0.8),
    max_height = math.floor(vim.o.lines * 0.6),
    focus_id = 'java-tools-db-cell',
  })
end

local HELP = {
  ']p [p   next / previous page',
  '<CR> K  whole value of the cell',
  'yc      yank cell',
  'yr      yank row as CSV',
  'yj      yank row as JSON',
  'yi      yank row as INSERT',
  'ya yA   yank page as CSV / JSON',
  'e       edit cell (\\N is NULL)',
  'u       undo the edit of a cell',
  ':w      save edits as UPDATEs',
  'R       run again',
  '<C-c>   cancel the running query',
  'q       close',
}

---@param st java-tools.db.Results
function M.attach(st)
  local buf = st.buf

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
  end

  map(']p', function()
    results.next_page(st)
  end, 'Next page')
  map('[p', function()
    if st.page > 1 then
      st.page = st.page - 1
      results.set_summary(st)
      results.render(st)
    end
  end, 'Previous page')
  map('<CR>', function()
    show_cell(st)
  end, 'Show cell')
  map('K', function()
    show_cell(st)
  end, 'Show cell')
  map('<2-LeftMouse>', function()
    show_cell(st)
  end, 'Show cell')

  map('yc', function()
    local r, c = results.cell_at_cursor(st)

    if r then
      local v = results.value(st, r, c)
      yank((v == vim.NIL or v == nil) and '' or tostring(v), 'cell')
    end
  end, 'Yank cell')

  local function row_values()
    local r = results.cell_at_cursor(st)

    if not r then
      return nil
    end

    local row = {}

    for c = 1, #st.columns do
      row[c] = results.value(st, r, c)
    end

    return row
  end

  map('yr', function()
    local row = row_values()

    if row then
      yank(grid.csv(st.columns, { row }, false), 'row as CSV')
    end
  end, 'Yank row as CSV')
  map('yj', function()
    local row = row_values()

    if row then
      yank(grid.json(st.columns, { row }), 'row as JSON')
    end
  end, 'Yank row as JSON')
  map('yi', function()
    local row = row_values()

    if row then
      local product = (jdbc.connected(st.root, st.src.id) or {}).product
      yank(
        grid.inserts(edit.source_table(st) or 'table_name', st.columns, { row }, grid.dialect(product)),
        'row as INSERT'
      )
    end
  end, 'Yank row as INSERT')
  map('ya', function()
    yank(grid.csv(st.columns, results.rows(st)), #results.rows(st) .. ' rows as CSV')
  end, 'Yank page as CSV')
  map('yA', function()
    yank(grid.json(st.columns, results.rows(st)), #results.rows(st) .. ' rows as JSON')
  end, 'Yank page as JSON')

  map('e', function()
    local r, c = results.cell_at_cursor(st)

    if not r then
      return
    end

    local v = results.value(st, r, c)
    local current = (v == vim.NIL or v == nil) and '\\N' or tostring(v)

    ui.prompt({ prompt = st.columns[c].name .. ' = ', default = current }, function(input)
      if input == nil then
        return
      end

      local key = ((st.page - 1) * st.max + r) .. ':' .. c
      local new = input == '\\N' and vim.NIL or input
      local orig = results.rows(st)[r][c]

      if new == orig or (new ~= vim.NIL and tostring(orig) == new) then
        st.changed[key] = nil
      else
        st.changed[key] = new
      end

      results.set_summary(st)
      results.render(st)
    end)
  end, 'Edit cell')

  map('u', function()
    local r, c = results.cell_at_cursor(st)

    if r then
      st.changed[((st.page - 1) * st.max + r) .. ':' .. c] = nil
      results.set_summary(st)
      results.render(st)
    end
  end, 'Undo cell edit')

  map('R', function()
    if st.rerun then
      st.rerun()
    end
  end, 'Run again')
  map('<C-c>', function()
    if st.running then
      st.cancelled = true
      jdbc.cancel(st.root, st.running)
    end
  end, 'Cancel query')
  map('q', '<cmd>close<cr>', 'Close')
  map('?', function()
    vim.lsp.util.open_floating_preview(HELP, 'text', { border = 'rounded', title = ' Results ' })
  end, 'Help')

  vim.api.nvim_create_autocmd('BufWriteCmd', {
    buffer = buf,
    callback = function()
      edit.save(st)
    end,
  })
end

return M
