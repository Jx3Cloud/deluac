---@mod java-tools.tools.database.results the results grid
---
---@brief [[
---Shows query results under the console, one buffer per console.
---
---Keys:
---  ]p [p    next and previous page (the next page is fetched on demand)
---  <CR> K   the whole value of the cell in a float
---  yc       yank the cell
---  yr yj yi yank the row as CSV, JSON or an INSERT
---  ya yA    yank the page as CSV or JSON
---  e        edit the cell (\N for NULL), u undo the edit of a cell
---  :w       turn edits into UPDATE statements, shown before they run
---  R        run the query again
---  <C-c>    cancel the running query
---  q        close, ? help
---@brief ]]

local grid = require('java-tools.tools.database.grid')
local jdbc = require('java-tools.tools.database.jdbc')
local util = require('java-tools.core.util')

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.database.results')

---@class java-tools.db.Results
---@field buf integer
---@field root string
---@field src java-tools.db.Source
---@field cancelled? boolean The user cancelled the running query.
---@field sql string
---@field columns { name: string, type: string, table?: string, column?: string }[]
---@field pages any[][][]
---@field page integer
---@field cursor? string helper cursor for the next page
---@field more boolean
---@field changed table<string, any>
---@field layout? java-tools.db.Layout
---@field summary string
---@field error? string
---@field running? integer request id
---@field max integer
---@field rerun? fun()
---@field pk? string[]

local by_buf = {} ---@type table<integer, java-tools.db.Results>

local function config()
  return require('java-tools.config.internal').tool('database')
end

---@param st java-tools.db.Results
---@return any[][]
local function rows(st)
  return st.pages[st.page] or {}
end

---@param st java-tools.db.Results
local function render(st)
  if not vim.api.nvim_buf_is_valid(st.buf) then
    return
  end

  local lines = { st.summary }
  local layout

  if st.error then
    vim.list_extend(lines, vim.split(st.error, '\n', { plain = true }))
  elseif st.columns and #st.columns > 0 then
    -- Changed cells of this page, by row index within the page.
    local changed = {}
    local base = (st.page - 1) * st.max

    for key, v in pairs(st.changed) do
      local r, c = key:match('^(%d+):(%d+)$')
      r = tonumber(r) - base

      if r >= 1 and r <= #rows(st) then
        changed[r .. ':' .. c] = v
      end
    end

    layout = grid.layout(st.columns, rows(st), {
      max_width = config().max_column_width or 40,
      changed = changed,
    })
    vim.list_extend(lines, layout.lines)
  end

  st.layout = layout
  vim.bo[st.buf].modifiable = true
  vim.api.nvim_buf_set_lines(st.buf, 0, -1, false, lines)
  vim.bo[st.buf].modifiable = false
  vim.bo[st.buf].modified = next(st.changed) ~= nil
  vim.api.nvim_buf_clear_namespace(st.buf, ns, 0, -1)

  vim.api.nvim_buf_set_extmark(st.buf, ns, 0, 0, {
    end_col = #lines[1],
    hl_group = st.error and 'DiagnosticError' or (st.running and 'DiagnosticWarn' or 'DiagnosticOk'),
  })

  if st.error then
    for i = 2, #lines do
      vim.api.nvim_buf_set_extmark(st.buf, ns, i - 1, 0, { end_col = #lines[i], hl_group = 'DiagnosticError' })
    end

    return
  end

  if layout then
    vim.api.nvim_buf_set_extmark(st.buf, ns, 1, 0, { end_col = #lines[2], hl_group = 'Title' })
    vim.api.nvim_buf_set_extmark(st.buf, ns, 2, 0, { end_col = #lines[3], hl_group = 'FloatBorder' })

    for _, n in ipairs(layout.nulls) do
      -- layout lines are offset by the summary line.
      vim.api.nvim_buf_set_extmark(st.buf, ns, n[1] + 1, n[2], { end_col = n[3], hl_group = 'Comment' })
    end

    local base = (st.page - 1) * st.max

    for key in pairs(st.changed) do
      local r, c = key:match('^(%d+):(%d+)$')
      r, c = tonumber(r) - base, tonumber(c)
      local range = layout.cells[r] and layout.cells[r][c]

      if range then
        vim.api.nvim_buf_set_extmark(st.buf, ns, r + 2, range[1], { end_col = range[2], hl_group = 'DiffChange' })
      end
    end
  end
end

---@param st java-tools.db.Results
local function set_summary(st, res)
  local n = #rows(st)
  local total = 0

  for _, p in ipairs(st.pages) do
    total = total + #p
  end

  local parts = {}

  if st.columns and #st.columns > 0 then
    table.insert(parts, ('%d rows%s'):format(n, st.more and '+' or ''))

    if #st.pages > 1 or st.more then
      table.insert(parts, ('page %d/%d%s, %d fetched'):format(st.page, #st.pages, st.more and '+' or '', total))
    end
  end

  if res and res.counts then
    table.insert(parts, res.counts)
  end

  if res and res.ms then
    table.insert(parts, res.ms .. ' ms')
  end

  -- Some databases end a cancelled call normally (MySQL's SLEEP returns 1), so say it.
  if res and res.cancelled then
    table.insert(parts, 'cancelled')
  end

  table.insert(parts, st.src.name)

  if next(st.changed) then
    table.insert(parts, vim.tbl_count(st.changed) .. ' edited, :w to save')
  end

  table.insert(parts, '? keys')
  st.summary = '✓ ' .. table.concat(parts, ' · ')
end

---Cell under the cursor: data row index in the page and column index.
---@param st java-tools.db.Results
---@return integer|nil r, integer|nil c
local function cell_at_cursor(st)
  if not st.layout then
    return nil
  end

  local pos = vim.api.nvim_win_get_cursor(0)
  local r = pos[1] - 3

  if r < 1 or r > #rows(st) then
    return nil
  end

  return r, grid.column_at(st.layout, r, pos[2])
end

---@param st java-tools.db.Results
---@param r integer
---@param c integer
---@return any
local function value(st, r, c)
  local key = ((st.page - 1) * st.max + r) .. ':' .. c

  if st.changed[key] ~= nil then
    return st.changed[key]
  end

  return rows(st)[r][c]
end

M.rows = rows
M.render = render
M.set_summary = set_summary
M.cell_at_cursor = cell_at_cursor
M.value = value

---The results buffer of a console, created and shown below it when needed.
---@param console_buf integer
---@param root string
---@param src java-tools.db.Source
---@return java-tools.db.Results
function M.for_console(console_buf, root, src)
  local key = vim.b[console_buf].java_tools_db_results
  local st = key and by_buf[key]

  if not st or not vim.api.nvim_buf_is_valid(st.buf) then
    local buf = vim.api.nvim_create_buf(false, true)
    vim.bo[buf].buftype = 'acwrite'
    vim.bo[buf].bufhidden = 'hide'
    vim.bo[buf].swapfile = false
    vim.bo[buf].filetype = 'java-tools-db-results'
    pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://db/results/' .. src.name)

    st = {
      buf = buf,
      root = root,
      src = src,
      sql = '',
      columns = {},
      pages = {},
      page = 1,
      more = false,
      changed = {},
      summary = '',
      max = config().max_rows or 500,
    }
    by_buf[buf] = st
    vim.b[console_buf].java_tools_db_results = buf
    require('java-tools.tools.database.results.keys').attach(st)

    vim.api.nvim_create_autocmd('BufWipeout', {
      buffer = buf,
      once = true,
      callback = function()
        by_buf[buf] = nil
      end,
    })
  end

  -- Show it below the console when no window has it.
  if #util.wins_of(st.buf) == 0 then
    local cur = vim.api.nvim_get_current_win()
    local height = math.max(8, math.floor(vim.o.lines * 0.35))
    vim.cmd(('belowright %dsplit'):format(height))
    vim.api.nvim_win_set_buf(0, st.buf)
    vim.wo.wrap = false
    vim.wo.number = false
    vim.wo.relativenumber = false
    vim.wo.cursorline = true
    vim.wo.list = false
    vim.wo.spell = false
    vim.api.nvim_set_current_win(cur)
  end

  return st
end

---Marks the results as waiting for a query.
---@param st java-tools.db.Results
---@param sql string
---@param id integer|nil
function M.running(st, sql, id)
  st.running = id
  st.cancelled = false
  st.summary = ('⏳ running on %s… <C-c> cancels'):format(st.src.name)
  st.sql = sql
  render(st)
end

---Shows the answer of a query: the last result set, with update counts summed.
---@param st java-tools.db.Results
---@param sql string
---@param res table helper answer
function M.show(st, sql, res)
  st.running = nil
  st.sql = sql
  st.changed = {}
  st.error = nil

  if not res.ok then
    st.error = res.error
    st.summary = '✗ ' .. st.src.name
    st.columns = {}
    st.pages = {}
    render(st)
    return
  end

  local counts = 0
  local has_count = false
  local last

  for _, r in ipairs(res.results or {}) do
    if r.columns then
      last = r
    elseif r.count then
      has_count = true
      counts = counts + r.count
    end
  end

  if last then
    st.columns = last.columns
    st.pages = { last.rows }
    st.page = 1
    st.cursor = last.cursor ~= vim.NIL and last.cursor or nil
    st.more = last.more == true
  else
    st.columns = {}
    st.pages = {}
    st.cursor = nil
    st.more = false
  end

  set_summary(st, {
    cancelled = st.cancelled,
    ms = res.ms,
    counts = has_count and (counts .. ' row(s) affected') or (not last and 'done' or nil),
  })
  render(st)

  for _, win in ipairs(util.wins_of(st.buf)) do
    pcall(vim.api.nvim_win_set_cursor, win, { math.min(4, vim.api.nvim_buf_line_count(st.buf)), 0 })
  end
end

---Fetches and shows the next page.
---@param st java-tools.db.Results
function M.next_page(st)
  if st.page < #st.pages then
    st.page = st.page + 1
    set_summary(st)
    render(st)
    return
  end

  if not st.more or not st.cursor then
    util.notify('No more rows')
    return
  end

  st.summary = '⏳ fetching the next page…'
  render(st)

  jdbc.fetch(st.root, st.cursor, st.max, function(res)
    if not res.ok then
      st.more = false
      util.error(res.error)
      set_summary(st)
      render(st)
      return
    end

    local r = res.results[1]
    table.insert(st.pages, r.rows)
    st.page = #st.pages
    st.more = r.more == true
    st.cursor = st.more and r.cursor or nil
    set_summary(st)
    render(st)
  end)
end

---@param buf integer
---@return java-tools.db.Results|nil
function M.get(buf)
  return by_buf[buf]
end

return M
