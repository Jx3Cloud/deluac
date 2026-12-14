---@mod java-tools.tools.database.browser the schema browser
---
---@brief [[
---A tree of the project's datasources, their schemas and tables.
---Children load when a node first opens, so large databases stay fast.
---
---Keys:
---  <CR> l   open or close a node (on a Redis source: the key browser)
---  h        close the node, or go to its parent
---  o        open the table's rows in the console
---  d        show the table's DDL
---  c        open the console of the datasource
---  y        yank the name
---  r        reload the node
---  a        add a connection, D remove a saved one
---  x        disconnect
---  q        close, ? help
---@brief ]]

local jdbc = require('java-tools.tools.database.jdbc')
local state = require('java-tools.tools.database.state')
local util = require('java-tools.core.util')
local loader = require('java-tools.tools.database.browser.load')

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.database.browser')

---@class java-tools.db.Node
---@field kind 'source'|'schema'|'table'|'group'|'leaf'|'message'
---@field label string
---@field detail? string
---@field open? boolean
---@field children? java-tools.db.Node[]
---@field loading? boolean
---@field src? java-tools.db.Source
---@field catalog? string
---@field schema? string
---@field table? string
---@field group? 'columns'|'keys'|'indexes'
---@field parent? java-tools.db.Node
---@field hl? string

---@class java-tools.db.Browser
---@field buf integer
---@field root string
---@field nodes java-tools.db.Node[]
---@field lines_to_node table<integer, java-tools.db.Node>

local browsers = {} ---@type table<integer, java-tools.db.Browser>

---@param b java-tools.db.Browser
local function render(b)
  if not vim.api.nvim_buf_is_valid(b.buf) then
    return
  end

  local lines = {}
  local marks = {}
  b.lines_to_node = {}

  local function walk(nodes, depth)
    for _, node in ipairs(nodes) do
      local has_children = node.kind ~= 'leaf' and node.kind ~= 'message'
      local icon = has_children and (node.open and '▾ ' or '▸ ') or '  '

      if node.kind == 'source' then
        local connected = node.src.kind == 'redis' and require('java-tools.tools.database.redis').is_connected(node.src)
          or jdbc.connected(b.root, node.src.id) ~= nil
        icon = icon .. (connected and '● ' or '○ ')
      end

      local prefix = string.rep('  ', depth) .. icon
      local line = prefix .. node.label

      if node.detail then
        line = line .. '  ' .. node.detail
      end

      table.insert(lines, line)
      b.lines_to_node[#lines] = node

      if node.detail then
        table.insert(marks, { #lines - 1, #prefix + #node.label + 2, #line, 'Comment' })
      end

      if node.hl then
        table.insert(marks, { #lines - 1, #prefix, #prefix + #node.label, node.hl })
      end

      if node.open then
        if node.loading then
          table.insert(lines, string.rep('  ', depth + 1) .. '  loading…')
          table.insert(marks, { #lines - 1, 0, #lines[#lines], 'Comment' })
        elseif node.children then
          walk(node.children, depth + 1)
        end
      end
    end
  end

  walk(b.nodes, 0)

  if #lines == 0 then
    lines = { '  No datasource found. Press a to add one.' }
  end

  vim.bo[b.buf].modifiable = true
  vim.api.nvim_buf_set_lines(b.buf, 0, -1, false, lines)
  vim.bo[b.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(b.buf, ns, 0, -1)

  for _, m in ipairs(marks) do
    pcall(vim.api.nvim_buf_set_extmark, b.buf, ns, m[1], m[2], { end_col = m[3], hl_group = m[4] })
  end
end

---@param b java-tools.db.Browser
local function source_nodes(b)
  local nodes = {}

  for _, src in ipairs(state.sources(b.root)) do
    table.insert(nodes, {
      kind = 'source',
      label = src.name,
      detail = src.origin,
      src = src,
      hl = 'Title',
    })
  end

  b.nodes = nodes
end

---@param b java-tools.db.Browser
---@return java-tools.db.Node|nil
local function current(b)
  return b.lines_to_node[vim.api.nvim_win_get_cursor(0)[1]]
end

---@param b java-tools.db.Browser
---@param node java-tools.db.Node
local function toggle(b, node)
  if node.kind == 'leaf' or node.kind == 'message' then
    return
  end

  if node.open then
    node.open = false
    render(b)
    return
  end

  node.open = true

  if node.children and node.kind ~= 'source' then
    render(b)
    return
  end

  node.loading = true
  render(b)
  loader.load(b, node, function()
    node.loading = false
    render(b)
  end)
end

---The nearest table of a node.
---@param node java-tools.db.Node|nil
---@return java-tools.db.Node|nil
local function table_of(node)
  while node and node.kind ~= 'table' do
    node = node.parent
  end

  return node
end

local HELP = {
  '<CR> l  open / close (Redis: key browser)',
  'h       close, or go to the parent',
  'o       open the table rows in the console',
  'd       DDL of the table',
  'c       console of the datasource',
  'y       yank the name',
  'r       reload',
  'a       add a connection',
  'D       remove a saved connection',
  'x       disconnect',
  'q       close',
}

---@param b java-tools.db.Browser
local function keymaps(b)
  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = b.buf, nowait = true, desc = desc })
  end

  local function with(fn)
    return function()
      local node = current(b)

      if node then
        fn(node)
      end
    end
  end

  map(
    '<CR>',
    with(function(n)
      toggle(b, n)
    end),
    'Open or close'
  )
  map(
    'l',
    with(function(n)
      toggle(b, n)
    end),
    'Open or close'
  )
  map(
    '<2-LeftMouse>',
    with(function(n)
      toggle(b, n)
    end),
    'Open or close'
  )
  map(
    'h',
    with(function(n)
      if n.open then
        n.open = false
        render(b)
      elseif n.parent then
        for line, other in pairs(b.lines_to_node) do
          if other == n.parent then
            vim.api.nvim_win_set_cursor(0, { line, 0 })
          end
        end
      end
    end),
    'Close or go to parent'
  )

  map(
    'o',
    with(function(n)
      local t = table_of(n)

      if not t then
        return
      end

      local console = require('java-tools.tools.database.console')
      local name = (t.schema or t.catalog) and ((t.schema or t.catalog) .. '.' .. t.table) or t.table
      local query = ('SELECT * FROM %s'):format(name)
      vim.cmd('wincmd p')
      console.open(b.root, t.src)
      local cbuf = vim.api.nvim_get_current_buf()
      local last = vim.api.nvim_buf_line_count(cbuf)
      vim.api.nvim_buf_set_lines(cbuf, last, last, false, { '', query .. ';' })
      vim.api.nvim_win_set_cursor(0, { last + 2, 0 })
      console.run_current(cbuf)
    end),
    'Open table rows'
  )

  map(
    'd',
    with(function(n)
      local t = table_of(n)

      if t then
        require('java-tools.tools.database.browser.ddl').ddl(b, t, function(text)
          util.scratch('java-tools://db/ddl/' .. t.table, vim.split(text, '\n', { plain = true }), { filetype = 'sql' })
        end)
      end
    end),
    'Show DDL'
  )

  map(
    'c',
    with(function(n)
      local src = n.src

      if src then
        vim.cmd('wincmd p')

        if src.kind == 'redis' then
          require('java-tools.tools.database.redis_ui').console(b.root, src)
        else
          require('java-tools.tools.database.console').open(b.root, src)
        end
      end
    end),
    'Open console'
  )

  map(
    'y',
    with(function(n)
      local text = n.kind == 'table' and n.table or n.label
      vim.fn.setreg('"', text)
      pcall(vim.fn.setreg, '+', text)
      util.notify('Yanked ' .. text)
    end),
    'Yank name'
  )

  map(
    'r',
    with(function(n)
      if n.kind == 'source' and not n.open then
        M.refresh(b)
        return
      end

      n.children = nil
      n.open = false
      toggle(b, n)
    end),
    'Reload'
  )

  map('R', function()
    M.refresh(b)
  end, 'Reload the datasource list')

  map('a', function()
    state.add(b.root, function()
      M.refresh(b)
    end)
  end, 'Add connection')
  map('D', function()
    state.remove(b.root)
    vim.defer_fn(function()
      M.refresh(b)
    end, 500)
  end, 'Remove saved connection')

  map(
    'x',
    with(function(n)
      local s = n
      while s and s.kind ~= 'source' do
        s = s.parent
      end

      if s then
        if s.src.kind == 'redis' then
          require('java-tools.tools.database.redis').close(s.src)
        else
          jdbc.disconnect(b.root, s.src)
        end

        s.children = nil
        s.open = false
        render(b)
      end
    end),
    'Disconnect'
  )

  map('q', '<cmd>close<cr>', 'Close')
  map('?', function()
    vim.lsp.util.open_floating_preview(HELP, 'text', { border = 'rounded', title = ' Database ' })
  end, 'Help')
end

---Rebuilds the list of datasources, keeping nothing open.
---@param b java-tools.db.Browser
function M.refresh(b)
  source_nodes(b)
  render(b)
end

---Opens the browser for the project of the current buffer.
---@param root string
function M.open(root)
  for buf, b in pairs(browsers) do
    if b.root == root and vim.api.nvim_buf_is_valid(buf) then
      local wins = util.wins_of(buf)

      if #wins > 0 then
        vim.api.nvim_set_current_win(wins[1])
      else
        vim.cmd('topleft vertical 45split')
        vim.api.nvim_win_set_buf(0, buf)
      end

      return
    end
  end

  vim.cmd('topleft vertical 45split')
  local buf = vim.api.nvim_create_buf(false, true)
  vim.api.nvim_win_set_buf(0, buf)
  vim.bo[buf].bufhidden = 'hide'
  vim.bo[buf].filetype = 'java-tools-db-browser'
  pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://db/' .. vim.fs.basename(root))
  vim.wo.number = false
  vim.wo.relativenumber = false
  vim.wo.wrap = false
  vim.wo.cursorline = true
  vim.wo.winfixwidth = true
  vim.wo.signcolumn = 'no'

  ---@type java-tools.db.Browser
  local b = { buf = buf, root = root, nodes = {}, lines_to_node = {} }
  browsers[buf] = b
  keymaps(b)
  M.refresh(b)

  vim.api.nvim_create_autocmd('BufWipeout', {
    buffer = buf,
    once = true,
    callback = function()
      browsers[buf] = nil
    end,
  })
end

---Builds the CREATE TABLE text of a table node.
---@param b java-tools.db.Browser
---@param node java-tools.db.Node
---@param cb fun(text: string)
function M.ddl(b, node, cb)
  require('java-tools.tools.database.browser.ddl').ddl(b, node, cb)
end

return M
