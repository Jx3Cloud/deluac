---@mod java-tools.tools.database.console the SQL console
---
---@brief [[
---One console per datasource: a real .sql file in stdpath('state'), so what you
---write there stays across sessions. Results show in a grid below it.
---
---Keys in a console:
---  <CR>          run the statement under the cursor
---  <CR> (visual) run the selection, statement by statement
---  <C-c>         cancel the running query
---  <prefix>qh    pick from the history of this datasource
---
---Statements run one after the other, and the last result set shows. A failing
---statement stops the rest. After CREATE, ALTER or DROP the completion catalog reloads.
---@brief ]]

local history = require('java-tools.tools.database.console.history')
local run = require('java-tools.tools.database.console.run')
local state = require('java-tools.tools.database.state')
local store = require('java-tools.tools.database.console.store')
local util = require('java-tools.core.util')

local M = {}

M.file = store.file
M.connect = run.connect
M.run_text = run.run_text
M.run_current = run.run_current
M.run_range = run.run_range
M.cancel = run.cancel
M.history_add = history.history_add
M.history = history.history

---Starts the in-process server so the console gets table and column completion.
---Consoles live outside the project, so nothing else would start it for them.
local function enable_server(buf)
  require('java-tools.core.server').enable()

  -- A console opened before the server was enabled missed its FileType event.
  if buf and vim.api.nvim_buf_is_valid(buf) and #vim.lsp.get_clients { bufnr = buf, name = 'java-tools' } == 0 then
    vim.schedule(function()
      if vim.api.nvim_buf_is_valid(buf) then
        vim.api.nvim_exec_autocmds('FileType', { buffer = buf, modeline = false, group = 'nvim.lsp.enable' })
      end
    end)
  end
end

---Sets up a console buffer opened from disk, in a later session for example.
---@param buf integer
function M.attach(buf)
  if vim.b[buf].java_tools_db then
    return
  end

  local path = vim.api.nvim_buf_get_name(buf)
  local key, id = path:match('/consoles/(%x+)/[^/]*%-(%w+)%.sql$')
  local root = key and (util.json(util.read_file(store.index_file())) or {})[key]

  if root and state.find(root, id) then
    vim.b[buf].java_tools_db = { root = root, id = id }
    M.keymaps(buf)
    enable_server(buf)
  end
end

---Opens the console of a datasource.
---@param root string
---@param src java-tools.db.Source
function M.open(root, src)
  local file = store.file(root, src)
  store.remember_root(root)

  if not util.exists(file) then
    util.write_file(
      file,
      ('-- %s\n-- %s\n-- <CR> runs the statement under the cursor, ? in the results lists keys.\n\n'):format(
        src.name,
        src.url or ''
      ),
      { private = true }
    )
  end

  local existing = vim.fn.bufnr(file)
  local wins = existing ~= -1 and util.wins_of(existing) or {}

  if #wins > 0 then
    vim.api.nvim_set_current_win(wins[1])
  else
    vim.cmd('edit ' .. vim.fn.fnameescape(file))
  end

  local buf = vim.api.nvim_get_current_buf()
  vim.b[buf].java_tools_db = { root = root, id = src.id }
  M.keymaps(buf)
  enable_server(buf)

  run.connect(root, src, function() end)
end

---@param buf integer
function M.keymaps(buf)
  if vim.b[buf].java_tools_db_keys then
    return
  end

  vim.b[buf].java_tools_db_keys = true

  vim.keymap.set('n', '<CR>', function()
    run.run_current(buf)
  end, { buffer = buf, desc = 'Run the statement under the cursor' })
  vim.keymap.set('x', '<CR>', function()
    local l1, l2 = vim.fn.line('v'), vim.fn.line('.')
    vim.api.nvim_feedkeys(vim.keycode('<Esc>'), 'nx', false)
    run.run_range(buf, math.min(l1, l2), math.max(l1, l2))
  end, { buffer = buf, desc = 'Run the selection' })
  vim.keymap.set('n', '<C-c>', function()
    run.cancel(buf)
  end, { buffer = buf, desc = 'Cancel the running query' })

  -- The tool keys for sql buffers (run, cancel, history, ...) under the prefix.
  pcall(function()
    require('java-tools.core.commands').set_keys(buf)
  end)
end

return M
